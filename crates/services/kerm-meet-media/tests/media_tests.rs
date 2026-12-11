//! Deterministic unit and in-process `WebRTC` loopback tests for `kerm-meet-media`.
//!
//! Runs with zero audio hardware and zero external network access.
#![expect(
    clippy::let_underscore_must_use,
    reason = "in-process loopback media tests ignore expected teardown errors"
)]

use std::{
    f32::consts::TAU,
    net::SocketAddr,
    sync::Once,
    time::{Duration, Instant},
};

use kerm_meet_media::{
    HD_VIDEO_MAX_HEIGHT, MAX_VP8_RTP_PAYLOAD, MeetMediaError, OPUS_FRAME_SAMPLES, OPUS_SAMPLE_RATE,
    OpusDecoder, OpusEncoder, PeerOutput, PlaybackMixer, VideoConstraints, VoicePeer,
    Vp8VideoEncoder, downmix_to_mono, i420_to_rgba, jingle_offer_to_sdp, mix_mono_frames,
    resample_mono, rfc6464_level_to_vu, rms_vu_level, sdp_answer_to_jingle, select_turns_service,
};
use kerm_meet_rt::{
    ExtDiscoService, JingleAnswer, JingleCandidate, JingleContent, JingleFingerprint,
    JingleHeaderExt, JingleOffer, JinglePayloadType, JingleSctpMap, JingleSource,
    JingleSourceContent, JingleSourceUpdate, JingleTransport,
};
use str0m::{
    Candidate, Event, Input, Output, Rtc, RtcConfig,
    change::{SdpAnswer, SdpOffer},
    format::Codec,
    media::{Direction, MediaKind, Pt},
    net::{Protocol, Receive},
    rtp::{ExtensionValues, RtpWrite, SeqNo, Ssrc},
};
use tracing_subscriber::EnvFilter;

static INIT_TRACING: Once = Once::new();

fn init_test_tracing() {
    INIT_TRACING.call_once(|| {
        if tracing_subscriber::fmt()
            .with_test_writer()
            .with_env_filter(EnvFilter::from_default_env())
            .try_init()
            .is_err()
        {
            // Global subscriber already installed by another test in this binary.
        }
    });
}

fn sine_frame(freq_hz: f32, amplitude: f32) -> Vec<f32> {
    (0..OPUS_FRAME_SAMPLES)
        .map(|i| {
            #[expect(clippy::cast_precision_loss, reason = "small sample index <= 960")]
            let t = i as f32 / OPUS_SAMPLE_RATE as f32;
            (TAU * freq_hz * t).sin() * amplitude
        })
        .collect()
}

#[test]
fn opus_encodes_and_decodes_sine_wave_with_nonzero_vu() -> Result<(), Box<dyn std::error::Error>> {
    let mut enc = OpusEncoder::new_voip()?;
    let mut dec = OpusDecoder::new_mono()?;
    let tone = sine_frame(440.0, 0.6);

    let mut last_vu = 0.0_f32;
    for _ in 0..5 {
        let pkt = enc.encode_frame(&tone)?;
        assert_ne!(pkt.len(), 0);
        let decoded = dec.decode_packet(&pkt)?;
        assert_eq!(decoded.len(), OPUS_FRAME_SAMPLES);
        last_vu = rms_vu_level(&decoded);
    }
    assert!(last_vu > 0.3, "expected strong VU level, got {last_vu}");
    assert!(rms_vu_level(&vec![0.0_f32; OPUS_FRAME_SAMPLES]).abs() < f32::EPSILON);
    Ok(())
}

#[test]
fn dsp_helpers_downmix_resample_mix_and_map_rfc6464() {
    let stereo = vec![0.2, 0.6, -0.4, 0.4];
    let mono = downmix_to_mono(&stereo, 2);
    assert_eq!(mono.len(), 2);
    assert!((mono[0] - 0.4).abs() < 1e-5);
    assert!(mono[1].abs() < 1e-5);

    let resampled = resample_mono(&vec![0.5; 441], 44_100, 48_000);
    assert_eq!(resampled.len(), 480);

    let loud_a = vec![0.9; 16];
    let loud_b = vec![0.9; 16];
    let mixed = mix_mono_frames(&[&loud_a, &loud_b]);
    assert!(mixed.iter().all(|&s| s <= 1.0 && s > 0.9));

    assert!(rfc6464_level_to_vu(0) > 0.99);
    assert!(rfc6464_level_to_vu(127).abs() < f32::EPSILON);
    assert!(rfc6464_level_to_vu(-127).abs() < f32::EPSILON);
    assert!((rfc6464_level_to_vu(-30) - 0.5).abs() < 0.02);
}

#[test]
fn selects_turns_tcp_service_with_credentials() {
    let services = vec![
        ExtDiscoService {
            service_type: "stun".to_owned(),
            host: "stun.example.org".to_owned(),
            port: 3478,
            transport: "udp".to_owned(),
            username: None,
            password: None,
        },
        ExtDiscoService {
            service_type: "turns".to_owned(),
            host: "coturn.example.org".to_owned(),
            port: 443,
            transport: "tcp".to_owned(),
            username: Some("u1".to_owned()),
            password: Some("p1".to_owned()),
        },
    ];
    let chosen = select_turns_service(&services);
    assert_eq!(chosen.map(|s| s.host.as_str()), Some("coturn.example.org"));
}

#[test]
fn jingle_offer_negotiates_session_accept_via_str0m() -> Result<(), Box<dyn std::error::Error>> {
    let offer = sample_jingle_offer();
    let local_addr: SocketAddr = "127.0.0.1:45000".parse()?;
    let relay_addr: SocketAddr = "203.0.113.10:50000".parse()?;

    let (_peer, answer) =
        VoicePeer::from_jingle_offer(&offer, local_addr, Some(relay_addr), true, Instant::now())?;

    assert_eq!(answer.sid, "sid-loop-1");
    assert_eq!(answer.contents.len(), 1);
    let audio = &answer.contents[0];
    assert_eq!(audio.media, "audio");
    assert_ne!(audio.transport.ufrag, "");
    assert_ne!(audio.transport.pwd, "");
    assert!(audio.transport.fingerprint.is_some());
    assert!(audio.transport.candidates.len() >= 2);
    Ok(())
}

#[test]
fn multi_content_jingle_offer_preserves_bundle_rtcp_mux_codecs_extmaps_and_sctpmap()
-> Result<(), Box<dyn std::error::Error>> {
    let offer = sample_multi_content_jingle_offer();
    let local_addr: SocketAddr = "127.0.0.1:45010".parse()?;

    let (_peer, answer) =
        VoicePeer::from_jingle_offer(&offer, local_addr, None, true, Instant::now())?;

    assert_eq!(answer.bundle_group, vec!["audio", "video", "data"]);
    assert_eq!(answer.contents.len(), 3);

    let audio = &answer.contents[0];
    assert_eq!(audio.name, "audio");
    assert_eq!(audio.media, "audio");
    assert!(audio.rtcp_mux);
    assert!(
        audio.payload_types.iter().any(|pt| pt.id == 111
            && pt.name.eq_ignore_ascii_case("opus")
            && pt.clockrate == 48_000)
    );
    assert!(
        audio
            .header_exts
            .iter()
            .any(|ext| ext.uri == "urn:ietf:params:rtp-hdrext:ssrc-audio-level")
    );

    let video = &answer.contents[1];
    assert_eq!(video.name, "video");
    assert_eq!(video.media, "video");
    assert!(video.rtcp_mux);
    assert!(
        video.payload_types.iter().any(|pt| pt.id == 100
            && pt.name.eq_ignore_ascii_case("vp8")
            && pt.clockrate == 90_000)
    );
    assert!(
        video
            .header_exts
            .iter()
            .any(|ext| ext.uri == "http://www.webrtc.org/experiments/rtp-hdrext/abs-send-time")
    );

    let data = &answer.contents[2];
    assert_eq!(data.name, "data");
    assert_eq!(data.media, "application");
    assert_eq!(
        data.transport.sctpmap,
        Some(JingleSctpMap {
            port: 5000,
            protocol: "webrtc-datachannel".to_owned(),
            streams: Some(1024),
        })
    );
    Ok(())
}

#[test]
fn sctp_data_round_trip_omits_rtp_description_in_session_accept()
-> Result<(), Box<dyn std::error::Error>> {
    let offer = sample_multi_content_jingle_offer();
    assert!(offer.has_sctp());

    let sdp_offer = jingle_offer_to_sdp(&offer)?;
    let mut rtc = RtcConfig::new()
        .clear_codecs()
        .enable_opus(true, false)
        .enable_vp8(true)
        .set_rtp_mode(true)
        .build(Instant::now());
    rtc.add_local_candidate(Candidate::host("127.0.0.1:45012".parse()?, "udp")?);
    rtc.direct_api().start_sctp(true);
    let sdp_answer = rtc.sdp_api().accept_offer(sdp_offer)?;
    let answer = sdp_answer_to_jingle(&offer, &sdp_answer, "me@example.org/res")?;

    let xml = kerm_meet_rt::xml::build_jingle_session_accept("acc-sctp-1", &answer);
    assert!(xml.contains("<sctpmap"), "expected <sctpmap in XML: {xml}");
    assert!(
        !xml.contains(r#"<description media="application""#),
        "SCTP data content must not emit RTP <description media=\"application\">: {xml}"
    );
    assert!(
        !xml.contains(r#"<description media="data""#),
        "SCTP data content must not emit RTP <description media=\"data\">: {xml}"
    );
    assert!(xml.contains(r#"<description media="audio""#));
    assert!(xml.contains(r#"<description media="video""#));
    Ok(())
}

#[test]
fn jingle_offer_to_sdp_routes_empty_media_audio_and_explicit_data_correctly()
-> Result<(), Box<dyn std::error::Error>> {
    let mut offer = sample_jingle_offer();
    offer.contents[0].name = "audio".to_owned();
    offer.contents[0].media.clear();

    let sdp_str = jingle_offer_to_sdp(&offer)?.to_sdp_string();
    assert!(
        sdp_str.contains("m=audio "),
        "expected m=audio for <content name=\"audio\" media=\"\">, got:\n{sdp_str}"
    );
    assert!(
        !sdp_str.contains("m=application "),
        "empty media with name=\"audio\" must not route to m=application:\n{sdp_str}"
    );

    let mut data_offer = sample_jingle_offer();
    data_offer.bundle_group = vec!["audio".to_owned(), "ch".to_owned()];
    data_offer.contents.push(JingleContent {
        name: "ch".to_owned(),
        creator: "initiator".to_owned(),
        senders: "both".to_owned(),
        media: "data".to_owned(),
        rtcp_mux: false,
        payload_types: Vec::new(),
        header_exts: Vec::new(),
        sources: Vec::new(),
        transport: sample_transport(),
    });
    let data_sdp = jingle_offer_to_sdp(&data_offer)?.to_sdp_string();
    assert!(data_sdp.contains("m=application "));
    assert!(!data_sdp.contains("m=data "));
    Ok(())
}

#[derive(Default)]
struct JingleLoopbackState {
    a_connected: bool,
    outbound_from_b: Vec<Vec<u8>>,
    decoded_on_b: Vec<f32>,
    decoded_ssrcs: Vec<u32>,
}

struct JingleLoopbackRig {
    rtc_a: Rtc,
    peer_b: VoicePeer,
    opus_pt: Pt,
    ssrc_a: u32,
}

#[test]
fn jingle_negotiated_bidirectional_loopback_decodes_decays_vu_and_respects_mute()
-> Result<(), Box<dyn std::error::Error>> {
    let mut now = Instant::now();
    let mut rig = setup_jingle_bidirectional_loopback(now)?;
    let mut state = JingleLoopbackState::default();
    let mut enc_a = OpusEncoder::new_voip()?;
    let (tone_a, tone_b) = (sine_frame(440.0, 0.65), sine_frame(660.0, 0.65));
    let (mut seq, mut ts) = (0_u64, 0_u32);

    // Phase 1: bidirectional audio (peer_b -> rtc_a and rtc_a -> peer_b).
    for _ in 0..70 {
        now += Duration::from_millis(20);
        if state.a_connected && rig.peer_b.is_connected() {
            rig.peer_b.send_pcm_frame(&tone_b, now);
            let pkt = enc_a.encode_frame(&tone_a)?;
            send_opus_rtp(
                &mut rig.rtc_a,
                rig.ssrc_a,
                rig.opus_pt,
                (seq, ts, now),
                (&pkt, -18),
            );
            seq += 1;
            ts = ts.wrapping_add(960);
        }
        pump_jingle_loopback_step(&mut rig, &mut state, now);
    }

    assert!(state.a_connected && rig.peer_b.is_connected());
    assert_bidirectional_audio(rig.ssrc_a, &state)?;
    assert_vu_levels_and_decay(&mut rig.peer_b);

    // Phase 2: mute peer_b, flush any in-flight packet from Phase 1, and confirm silence.
    rig.peer_b.set_muted(true);
    now += Duration::from_millis(20);
    pump_jingle_loopback_step(&mut rig, &mut state, now);
    state.outbound_from_b.clear();
    for _ in 0..20 {
        now += Duration::from_millis(20);
        rig.peer_b.send_pcm_frame(&tone_b, now);
        pump_jingle_loopback_step(&mut rig, &mut state, now);
    }
    assert!(
        state.outbound_from_b.is_empty(),
        "muted peer_b must not transmit outbound audio RTP (got {} packets)",
        state.outbound_from_b.len()
    );
    let muted_snap = rig.peer_b.snapshot_levels_and_decay();
    assert!(
        muted_snap.local_level.abs() < f32::EPSILON,
        "muted peer_b must report local_level == 0.0, got {}",
        muted_snap.local_level
    );
    Ok(())
}

fn assert_bidirectional_audio(
    ssrc_a: u32,
    state: &JingleLoopbackState,
) -> Result<(), Box<dyn std::error::Error>> {
    assert!(
        !state.outbound_from_b.is_empty(),
        "rtc_a should receive Opus RTP from peer_b"
    );
    let mut dec_a = OpusDecoder::new_mono()?;
    let mut decoded_on_a = Vec::new();
    for payload in &state.outbound_from_b {
        decoded_on_a.extend_from_slice(&dec_a.decode_packet(payload)?);
    }
    assert!(rms_vu_level(&decoded_on_a) > 0.25);

    assert!(
        !state.decoded_on_b.is_empty(),
        "peer_b should emit PeerOutput::DecodedAudio from rtc_a"
    );
    assert!(state.decoded_ssrcs.iter().all(|&s| s == ssrc_a));
    assert!(rms_vu_level(&state.decoded_on_b) > 0.25);
    Ok(())
}

fn assert_vu_levels_and_decay(peer_b: &mut VoicePeer) {
    let snap1 = peer_b.snapshot_levels_and_decay();
    let vu1 = snap1
        .remote_levels
        .get("ep_offerer")
        .copied()
        .unwrap_or(0.0);
    assert!(vu1 > 0.2, "expected non-zero remote VU, got {vu1}");
    assert!(snap1.local_level > 0.2, "expected non-zero local VU");

    let snap2 = peer_b.snapshot_levels_and_decay();
    let vu2 = snap2
        .remote_levels
        .get("ep_offerer")
        .copied()
        .unwrap_or(0.0);
    assert!(vu2 < vu1, "remote VU must decay ({vu2} < {vu1})");
    assert!(
        snap2.local_level < snap1.local_level,
        "local VU must decay ({} < {})",
        snap2.local_level,
        snap1.local_level
    );
}

fn setup_jingle_bidirectional_loopback(
    now: Instant,
) -> Result<JingleLoopbackRig, Box<dyn std::error::Error>> {
    init_test_tracing();
    let addr_a: SocketAddr = "127.0.0.1:44001".parse()?;
    let addr_b: SocketAddr = "127.0.0.1:44002".parse()?;

    let mut rtc_a = RtcConfig::new().set_rtp_mode(true).build(now);
    rtc_a.add_local_candidate(Candidate::host(addr_a, "udp")?);
    let mut changes = rtc_a.sdp_api();
    let mid_a = changes.add_media(MediaKind::Audio, Direction::SendRecv, None, None, None);
    let (sdp_offer, pending_a) = changes.apply().ok_or("expected SDP offer from rtc_a")?;

    let ssrc_a = 400_004_u32;
    let jingle_offer = sdp_offer_to_jingle(&sdp_offer, ssrc_a, "ep_offerer")?;
    let (peer_b, jingle_answer) =
        VoicePeer::from_jingle_offer(&jingle_offer, addr_b, None, false, now)?;
    let sdp_answer = jingle_answer_to_sdp(&jingle_answer)?;
    rtc_a.sdp_api().accept_answer(pending_a, sdp_answer)?;

    rtc_a
        .direct_api()
        .declare_stream_tx(Ssrc::from(ssrc_a), None, mid_a, Some("a".into()));
    let opus_pt = rtc_a
        .codec_config()
        .params()
        .iter()
        .find(|p| p.spec().codec == Codec::Opus)
        .map(str0m::format::PayloadParams::pt)
        .ok_or("missing Opus payload type")?;

    Ok(JingleLoopbackRig {
        rtc_a,
        peer_b,
        opus_pt,
        ssrc_a,
    })
}

fn sdp_offer_to_jingle(
    sdp_offer: &SdpOffer,
    ssrc: u32,
    endpoint_id: &str,
) -> Result<JingleOffer, Box<dyn std::error::Error>> {
    let as_answer = SdpAnswer::from_sdp_string(
        &sdp_offer
            .to_sdp_string()
            .replace("a=setup:actpass", "a=setup:active"),
    )?;
    let stub = JingleOffer {
        iq_id: "j-bidir".to_owned(),
        from: "room@muc.example.org/focus".to_owned(),
        sid: "sid-bidir-1".to_owned(),
        initiator: "room@muc.example.org/focus".to_owned(),
        bundle_group: Vec::new(),
        contents: Vec::new(),
    };
    let mut parsed = sdp_answer_to_jingle(&stub, &as_answer, "")?;
    for content in &mut parsed.contents {
        if let Some(fp) = content.transport.fingerprint.as_mut() {
            "actpass".clone_into(&mut fp.setup);
        }
        if content.media == "audio" {
            content.sources.push(sample_audio_source(ssrc, endpoint_id));
        }
    }
    Ok(JingleOffer {
        bundle_group: parsed.bundle_group,
        contents: parsed.contents,
        ..stub
    })
}

fn jingle_answer_to_sdp(answer: &JingleAnswer) -> Result<SdpAnswer, Box<dyn std::error::Error>> {
    let as_offer = JingleOffer {
        iq_id: "j-ans".to_owned(),
        from: answer.responder.clone(),
        sid: answer.sid.clone(),
        initiator: answer.initiator.clone(),
        bundle_group: answer.bundle_group.clone(),
        contents: answer.contents.clone(),
    };
    let sdp = jingle_offer_to_sdp(&as_offer)?.to_sdp_string();
    Ok(SdpAnswer::from_sdp_string(&sdp)?)
}

fn pump_jingle_loopback_step(
    rig: &mut JingleLoopbackRig,
    state: &mut JingleLoopbackState,
    now: Instant,
) {
    while let Ok(output) = rig.rtc_a.poll_output() {
        match output {
            Output::Transmit(tx) => {
                rig.peer_b
                    .handle_receive(tx.source, tx.destination, &tx.contents, now);
            }
            Output::Event(Event::Connected) => state.a_connected = true,
            Output::Event(Event::RtpPacket(pkt)) if !pkt.payload.is_empty() => {
                state.outbound_from_b.push(pkt.payload.to_vec());
            }
            Output::Timeout(_) => break,
            Output::Event(_) => {}
        }
    }
    while let Some(out) = rig.peer_b.poll_step() {
        match out {
            PeerOutput::Transmit {
                source,
                destination,
                contents,
            } => {
                if let Ok(recv) = Receive::new(Protocol::Udp, source, destination, &contents) {
                    let _ = rig.rtc_a.handle_input(Input::Receive(now, recv));
                }
            }
            PeerOutput::DecodedAudio { ssrc, pcm } => {
                assert_eq!(pcm.len(), OPUS_FRAME_SAMPLES);
                state.decoded_ssrcs.push(ssrc);
                state.decoded_on_b.extend_from_slice(&pcm);
            }
            PeerOutput::Timeout(_) => break,
            PeerOutput::StateChanged(_)
            | PeerOutput::DominantSpeakerChanged(_)
            | PeerOutput::EncodedVideo(_)
            | PeerOutput::KeyframeRequested => {}
        }
    }
    let _ = rig.rtc_a.handle_input(Input::Timeout(now));
    rig.peer_b.handle_timeout(now);
}

#[test]
fn jingle_offer_to_sdp_rejects_crlf_and_control_char_injection() {
    let mut bad_ufrag = sample_jingle_offer();
    bad_ufrag.contents[0].transport.ufrag = "abc\r\na=setup:passive".to_owned();
    assert!(matches!(
        jingle_offer_to_sdp(&bad_ufrag),
        Err(MeetMediaError::Sdp(_))
    ));

    let mut bad_cname = sample_jingle_offer();
    bad_cname.contents[0].sources[0].cname = Some("jvb\na=ice-pwd:injected".to_owned());
    assert!(matches!(
        jingle_offer_to_sdp(&bad_cname),
        Err(MeetMediaError::Sdp(_))
    ));

    let mut bad_bundle = sample_jingle_offer();
    bad_bundle.bundle_group = vec!["audio\r\nm=video".to_owned()];
    assert!(matches!(
        jingle_offer_to_sdp(&bad_bundle),
        Err(MeetMediaError::Sdp(_))
    ));

    let mut bad_candidate_ip = sample_jingle_offer();
    bad_candidate_ip.contents[0].transport.candidates[0].ip = "127.0.0.1\r\n".to_owned();
    assert!(matches!(
        jingle_offer_to_sdp(&bad_candidate_ip),
        Err(MeetMediaError::Sdp(_))
    ));

    let mut bad_param = sample_jingle_offer();
    bad_param.contents[0].payload_types[0].parameters =
        vec![("minptime".to_owned(), "10\0extra".to_owned())];
    assert!(matches!(
        jingle_offer_to_sdp(&bad_param),
        Err(MeetMediaError::Sdp(_))
    ));
}

#[test]
fn in_process_str0m_loopback_exchanges_opus_audio_and_vu_levels()
-> Result<(), Box<dyn std::error::Error>> {
    let mut now = Instant::now();
    let addr_a: SocketAddr = "127.0.0.1:41001".parse()?;
    let addr_b: SocketAddr = "127.0.0.1:41002".parse()?;

    let mut rtc_a = Rtc::new(now);
    rtc_a.add_local_candidate(Candidate::host(addr_a, "udp")?);
    let mut changes = rtc_a.sdp_api();
    let _mid_a = changes.add_media(MediaKind::Audio, Direction::SendRecv, None, None, None);
    let (offer, pending_a) = changes.apply().ok_or("expected SDP offer from peer A")?;

    let mut rtc_b = Rtc::new(now);
    rtc_b.add_local_candidate(Candidate::host(addr_b, "udp")?);
    let answer = rtc_b.sdp_api().accept_offer(offer)?;
    rtc_a.sdp_api().accept_answer(pending_a, answer)?;

    let mut peer_b = VoicePeer::from_rtc(rtc_b, None, false)?;
    let mut a_connected = false;
    let mut decoded_from_b = Vec::new();
    let mut dec_a = OpusDecoder::new_mono()?;
    let tone = sine_frame(440.0, 0.7);

    for step in 0..80 {
        now += Duration::from_millis(20);
        if a_connected && peer_b.is_connected() && step % 2 == 0 {
            peer_b.send_pcm_frame(&tone, now);
        }

        pump_rtc_a(
            &mut rtc_a,
            &mut peer_b,
            (&mut a_connected, &mut dec_a, &mut decoded_from_b),
            now,
        );
        pump_peer_b(&mut peer_b, &mut rtc_a, now);

        let _ = rtc_a.handle_input(Input::Timeout(now));
        peer_b.handle_timeout(now);
    }

    assert!(a_connected, "peer A should complete ICE+DTLS handshake");
    assert!(
        peer_b.is_connected(),
        "peer B should complete ICE+DTLS handshake"
    );
    assert!(
        !decoded_from_b.is_empty(),
        "peer A should receive Opus audio from peer B"
    );
    let received_vu = rms_vu_level(&decoded_from_b);
    assert!(
        received_vu > 0.25,
        "expected audible Opus payload, got VU {received_vu}"
    );
    Ok(())
}

fn pump_rtc_a(
    rtc_a: &mut Rtc,
    peer_b: &mut VoicePeer,
    rx: (&mut bool, &mut OpusDecoder, &mut Vec<f32>),
    now: Instant,
) {
    let (a_connected, dec_a, decoded_out) = rx;
    while let Ok(output) = rtc_a.poll_output() {
        match output {
            Output::Transmit(tx) => {
                peer_b.handle_receive(tx.source, tx.destination, &tx.contents, now);
            }
            Output::Event(Event::Connected) => *a_connected = true,
            Output::Event(Event::MediaData(data)) if data.params.spec().codec.is_audio() => {
                if let Ok(pcm) = dec_a.decode_packet(&data.data) {
                    decoded_out.extend_from_slice(&pcm);
                }
            }
            Output::Timeout(_) => break,
            Output::Event(_) => {}
        }
    }
}

fn pump_peer_b(peer_b: &mut VoicePeer, rtc_a: &mut Rtc, now: Instant) {
    while let Some(out) = peer_b.poll_step() {
        match out {
            PeerOutput::Transmit {
                source,
                destination,
                contents,
            } => {
                if let Ok(recv) = Receive::new(Protocol::Udp, source, destination, &contents) {
                    let _ = rtc_a.handle_input(Input::Receive(now, recv));
                }
            }
            PeerOutput::Timeout(_) => break,
            PeerOutput::DecodedAudio { .. }
            | PeerOutput::StateChanged(_)
            | PeerOutput::DominantSpeakerChanged(_)
            | PeerOutput::EncodedVideo(_)
            | PeerOutput::KeyframeRequested => {}
        }
    }
}

struct MultiSsrcRig {
    rtc_a: Rtc,
    peer_b: VoicePeer,
    opus_pt: Pt,
    ssrc_a: u32,
    ssrc_b: u32,
}

fn setup_multi_ssrc_loopback(now: Instant) -> Result<MultiSsrcRig, Box<dyn std::error::Error>> {
    init_test_tracing();
    let addr_a: SocketAddr = "127.0.0.1:42001".parse()?;
    let addr_b: SocketAddr = "127.0.0.1:42002".parse()?;

    let mut rtc_a = RtcConfig::new().set_rtp_mode(true).build(now);
    rtc_a.add_local_candidate(Candidate::host(addr_a, "udp")?);
    let mut changes = rtc_a.sdp_api();
    let mid_a = changes.add_media(MediaKind::Audio, Direction::SendRecv, None, None, None);
    let (offer, pending_a) = changes.apply().ok_or("expected SDP offer from peer A")?;

    let mut rtc_b = RtcConfig::new().set_rtp_mode(true).build(now);
    rtc_b.add_local_candidate(Candidate::host(addr_b, "udp")?);
    let answer = rtc_b.sdp_api().accept_offer(offer)?;
    rtc_a.sdp_api().accept_answer(pending_a, answer)?;

    let (ssrc_a, ssrc_b) = (100_001_u32, 200_002_u32);
    rtc_a
        .direct_api()
        .declare_stream_tx(Ssrc::from(ssrc_a), None, mid_a, Some("a".into()));
    rtc_a
        .direct_api()
        .declare_stream_tx(Ssrc::from(ssrc_b), None, mid_a, Some("b".into()));

    let opus_pt = rtc_a
        .codec_config()
        .params()
        .iter()
        .find(|p| p.spec().codec.is_audio())
        .map(str0m::format::PayloadParams::pt)
        .ok_or("missing audio payload type")?;

    let mut peer_b = VoicePeer::from_rtc(rtc_b, None, false)?;
    peer_b.apply_sources_added(&JingleSourceUpdate {
        sid: "sid-multi".to_owned(),
        contents: vec![JingleSourceContent {
            media: "audio".to_owned(),
            sources: vec![
                sample_audio_source(ssrc_a, "ep_a"),
                sample_audio_source(ssrc_b, "ep_b"),
            ],
        }],
    });
    Ok(MultiSsrcRig {
        rtc_a,
        peer_b,
        opus_pt,
        ssrc_a,
        ssrc_b,
    })
}

fn sample_audio_source(ssrc: u32, ep: &str) -> JingleSource {
    JingleSource {
        ssrc,
        cname: Some("jvb".to_owned()),
        msid: Some(format!("{ep} a0")),
        endpoint_id: Some(ep.to_owned()),
    }
}

fn send_opus_rtp(
    rtc: &mut Rtc,
    ssrc: u32,
    pt: Pt,
    timing: (u64, u32, Instant),
    audio: (&[u8], i8),
) {
    let (seq, ts, now) = timing;
    let (payload, dbov) = audio;
    let ext = ExtensionValues {
        audio_level: Some(dbov),
        voice_activity: Some(true),
        ..Default::default()
    };
    if let Some(stream) = rtc.direct_api().stream_tx(&Ssrc::from(ssrc)) {
        stream.write_rtp(RtpWrite::new(pt, SeqNo::from(seq), ts, now, payload).ext_vals(ext));
    }
}

fn step_multi_ssrc_exchange(
    rig: &mut MultiSsrcRig,
    a_connected: &mut bool,
    mixer: &mut PlaybackMixer,
    counts: (&mut usize, &mut usize),
    now: Instant,
) -> Option<Vec<f32>> {
    let (count_a, count_b) = counts;
    for (src, dst, bytes) in drain_rtc_a_transmits(&mut rig.rtc_a, a_connected) {
        rig.peer_b.handle_receive(src, dst, &bytes, now);
        pump_peer_b_rx(
            &mut rig.peer_b,
            &mut rig.rtc_a,
            mixer,
            (count_a, count_b, rig.ssrc_a, rig.ssrc_b),
            now,
        );
    }
    pump_peer_b_rx(
        &mut rig.peer_b,
        &mut rig.rtc_a,
        mixer,
        (count_a, count_b, rig.ssrc_a, rig.ssrc_b),
        now,
    );
    let frame = mixer.pop_mixed_frame();
    let _ = rig.rtc_a.handle_input(Input::Timeout(now));
    rig.peer_b.handle_timeout(now);
    frame
}

#[test]
fn multi_ssrc_demux_attributes_vu_and_mixes_concurrent_speakers()
-> Result<(), Box<dyn std::error::Error>> {
    let mut now = Instant::now();
    let mut rig = setup_multi_ssrc_loopback(now)?;
    let (mut enc_a, mut enc_b) = (OpusEncoder::new_voip()?, OpusEncoder::new_voip()?);
    let (tone_a, tone_b) = (sine_frame(440.0, 0.55), sine_frame(880.0, 0.55));
    let (mut a_connected, mut seq, mut ts) = (false, 0_u64, 0_u32);
    let (mut count_a, mut count_b) = (0_usize, 0_usize);
    let mut mixer = PlaybackMixer::default();
    let mut mixed_frames = Vec::new();

    for _ in 0..70 {
        now += Duration::from_millis(20);
        if a_connected && rig.peer_b.is_connected() {
            let (pkt_a, pkt_b) = (enc_a.encode_frame(&tone_a)?, enc_b.encode_frame(&tone_b)?);
            let timing = (seq, ts, now);
            send_opus_rtp(
                &mut rig.rtc_a,
                rig.ssrc_a,
                rig.opus_pt,
                timing,
                (&pkt_a, -18),
            );
            send_opus_rtp(
                &mut rig.rtc_a,
                rig.ssrc_b,
                rig.opus_pt,
                timing,
                (&pkt_b, -24),
            );
            seq += 1;
            ts = ts.wrapping_add(960);
        }
        if let Some(mixed) = step_multi_ssrc_exchange(
            &mut rig,
            &mut a_connected,
            &mut mixer,
            (&mut count_a, &mut count_b),
            now,
        ) {
            mixed_frames.push(mixed);
        }
    }

    assert!(a_connected && rig.peer_b.is_connected());
    assert_multi_ssrc_outcomes(
        &mut rig.peer_b,
        rig.ssrc_a,
        (count_a, count_b),
        mixed_frames,
    );
    Ok(())
}

fn assert_multi_ssrc_outcomes(
    peer_b: &mut VoicePeer,
    ssrc_a: u32,
    counts: (usize, usize),
    mixed_frames: Vec<Vec<f32>>,
) {
    let (count_a, count_b) = counts;
    assert!(
        count_a >= 10 && count_b >= 10,
        "both SSRCs must decode independently (got a={count_a}, b={count_b})"
    );
    let levels = peer_b.snapshot_levels_and_decay();
    let vu_a = levels.remote_levels.get("ep_a").copied().unwrap_or(0.0);
    let vu_b = levels.remote_levels.get("ep_b").copied().unwrap_or(0.0);
    assert!(
        vu_a > 0.2 && vu_b > 0.2,
        "both ep_a ({vu_a}) and ep_b ({vu_b}) must report non-zero VU levels"
    );
    assert!(
        mixed_frames.len() <= count_a.max(count_b) + 1,
        "concurrent frames must mix to single duration, not concatenate (mixed={}, a={count_a}, b={count_b})",
        mixed_frames.len()
    );
    assert!(mixed_frames.iter().all(|f| f.len() == OPUS_FRAME_SAMPLES));
    let all_mixed: Vec<f32> = mixed_frames.into_iter().flatten().collect();
    assert!(rms_vu_level(&all_mixed) > 0.25);
    assert!(all_mixed.iter().all(|&s| (-1.0..=1.0).contains(&s)));

    peer_b.apply_sources_removed(&JingleSourceUpdate {
        sid: "sid-multi".to_owned(),
        contents: vec![JingleSourceContent {
            media: "audio".to_owned(),
            sources: vec![sample_audio_source(ssrc_a, "ep_a")],
        }],
    });
    let after_remove = peer_b.snapshot_levels_and_decay();
    assert!(!after_remove.remote_levels.contains_key("ep_a"));
    assert!(after_remove.remote_levels.contains_key("ep_b"));
}

fn source_content(media: &str, sources: Vec<JingleSource>) -> JingleSourceContent {
    JingleSourceContent {
        media: media.to_owned(),
        sources,
    }
}

fn source_update(contents: Vec<JingleSourceContent>) -> JingleSourceUpdate {
    JingleSourceUpdate {
        sid: "sid-multi".to_owned(),
        contents,
    }
}

#[test]
fn combined_video_audio_source_add_and_video_remove_preserves_audio()
-> Result<(), Box<dyn std::error::Error>> {
    let mut now = Instant::now();
    let mut rig = setup_multi_ssrc_loopback(now)?;
    rig.peer_b
        .apply_sources_removed(&source_update(vec![source_content(
            "audio",
            vec![
                sample_audio_source(rig.ssrc_a, "ep_a"),
                sample_audio_source(rig.ssrc_b, "ep_b"),
            ],
        )]));
    // Combined video-first + audio-second source-add.
    rig.peer_b.apply_sources_added(&source_update(vec![
        source_content(
            "video",
            vec![sample_audio_source(rig.ssrc_b, "ep_video_only")],
        ),
        source_content("audio", vec![sample_audio_source(rig.ssrc_a, "ep_cam")]),
    ]));

    let (count_audio, _) = pump_dual_ssrc_tone(&mut rig, &mut now)?;
    assert!(
        count_audio >= 10,
        "audio SSRC must decode (got {count_audio})"
    );
    let before = rig.peer_b.snapshot_levels_and_decay();
    assert!(before.remote_levels.get("ep_cam").copied().unwrap_or(0.0) > 0.2);
    assert!(!before.remote_levels.contains_key("ep_video_only"));
    assert!(
        before
            .remote_levels
            .contains_key(&format!("ssrc:{}", rig.ssrc_b))
    );

    // Video-only source-remove (e.g. camera off) must preserve audio SSRC, decoder, and VU.
    rig.peer_b
        .apply_sources_removed(&source_update(vec![source_content(
            "video",
            vec![
                sample_audio_source(rig.ssrc_b, "ep_video_only"),
                sample_audio_source(rig.ssrc_a, "ep_cam"),
            ],
        )]));
    let after = rig.peer_b.snapshot_levels_and_decay();
    assert!(after.remote_levels.get("ep_cam").copied().unwrap_or(0.0) > 0.1);
    Ok(())
}

fn pump_dual_ssrc_tone(
    rig: &mut MultiSsrcRig,
    now: &mut Instant,
) -> Result<(usize, usize), Box<dyn std::error::Error>> {
    let (mut enc, tone) = (OpusEncoder::new_voip()?, sine_frame(440.0, 0.55));
    let (mut a_connected, mut seq, mut ts) = (false, 0_u64, 0_u32);
    let (mut count_a, mut count_b) = (0_usize, 0_usize);
    let mut mixer = PlaybackMixer::default();

    for _ in 0..70 {
        *now += Duration::from_millis(20);
        if a_connected && rig.peer_b.is_connected() {
            let pkt = enc.encode_frame(&tone)?;
            let timing = (seq, ts, *now);
            send_opus_rtp(&mut rig.rtc_a, rig.ssrc_a, rig.opus_pt, timing, (&pkt, -18));
            send_opus_rtp(&mut rig.rtc_a, rig.ssrc_b, rig.opus_pt, timing, (&pkt, -18));
            seq += 1;
            ts = ts.wrapping_add(960);
        }
        let _ = step_multi_ssrc_exchange(
            rig,
            &mut a_connected,
            &mut mixer,
            (&mut count_a, &mut count_b),
            *now,
        );
    }
    Ok((count_a, count_b))
}

fn drain_rtc_a_transmits(
    rtc_a: &mut Rtc,
    a_connected: &mut bool,
) -> Vec<(SocketAddr, SocketAddr, Vec<u8>)> {
    let mut packets = Vec::new();
    while let Ok(output) = rtc_a.poll_output() {
        match output {
            Output::Transmit(tx) => {
                packets.push((tx.source, tx.destination, tx.contents.to_vec()));
            }
            Output::Event(Event::Connected) => *a_connected = true,
            Output::Timeout(_) => break,
            Output::Event(_) => {}
        }
    }
    packets
}

fn pump_peer_b_rx(
    peer_b: &mut VoicePeer,
    rtc_a: &mut Rtc,
    mixer: &mut PlaybackMixer,
    counts: (&mut usize, &mut usize, u32, u32),
    now: Instant,
) {
    let (count_a, count_b, ssrc_a, ssrc_b) = counts;
    while let Some(out) = peer_b.poll_step() {
        match out {
            PeerOutput::Transmit {
                source,
                destination,
                contents,
            } => {
                if let Ok(recv) = Receive::new(Protocol::Udp, source, destination, &contents) {
                    let _ = rtc_a.handle_input(Input::Receive(now, recv));
                }
            }
            PeerOutput::DecodedAudio { ssrc, pcm } => {
                assert_eq!(pcm.len(), OPUS_FRAME_SAMPLES);
                if ssrc == ssrc_a {
                    *count_a += 1;
                } else if ssrc == ssrc_b {
                    *count_b += 1;
                }
                mixer.push(ssrc, pcm);
            }
            PeerOutput::Timeout(_) => break,
            PeerOutput::StateChanged(_)
            | PeerOutput::DominantSpeakerChanged(_)
            | PeerOutput::EncodedVideo(_)
            | PeerOutput::KeyframeRequested => {}
        }
    }
}

#[derive(Default)]
struct CodecFilterState {
    a_connected: bool,
    outbound_from_b: Vec<(Pt, Vec<u8>)>,
    decoded_on_b: usize,
}

#[test]
fn voice_peer_selects_opus_over_pcmu_and_cn_and_ignores_non_opus_rtp()
-> Result<(), Box<dyn std::error::Error>> {
    let mut now = Instant::now();
    let (mut rtc_a, mut peer_b, ssrc_a) = setup_pcmu_cn_opus_loopback(now)?;
    let mut state = CodecFilterState::default();
    let (mut seq, mut ts) = (0_u64, 0_u32);
    let tone = sine_frame(440.0, 0.7);

    // Phase 1: send outbound audio from peer_b and feed PCMU (pt 0) / CN (pt 13) into peer_b.
    for step in 0..60 {
        now += Duration::from_millis(20);
        if state.a_connected && peer_b.is_connected() {
            peer_b.send_pcm_frame(&tone, now);
            let (pt, payload): (Pt, &[u8]) = if step % 2 == 0 {
                (Pt::from(0), &[0x7f; 160])
            } else {
                (Pt::from(13), &[0x30, 0x10])
            };
            send_opus_rtp(&mut rtc_a, ssrc_a, pt, (seq, ts, now), (payload, -10));
            seq += 1;
            ts = ts.wrapping_add(160);
        }
        pump_codec_filter_step(&mut rtc_a, &mut peer_b, &mut state, now);
    }

    assert!(state.a_connected && peer_b.is_connected());
    assert_outbound_opus_and_non_opus_ignored(&mut peer_b, &state)?;

    // Phase 2: send real Opus (pt 111) into peer_b and confirm it decodes and updates VU.
    let mut enc_a = OpusEncoder::new_voip()?;
    for _ in 0..20 {
        now += Duration::from_millis(20);
        let pkt = enc_a.encode_frame(&tone)?;
        send_opus_rtp(
            &mut rtc_a,
            ssrc_a,
            Pt::from(111),
            (seq, ts, now),
            (&pkt, -18),
        );
        seq += 1;
        ts = ts.wrapping_add(960);
        pump_codec_filter_step(&mut rtc_a, &mut peer_b, &mut state, now);
    }
    assert!(
        state.decoded_on_b >= 10,
        "Opus packets must decode normally"
    );
    let levels = peer_b.snapshot_levels_and_decay();
    assert!(levels.remote_levels.get("ep_pcmu").copied().unwrap_or(0.0) > 0.2);
    Ok(())
}

fn assert_outbound_opus_and_non_opus_ignored(
    peer_b: &mut VoicePeer,
    state: &CodecFilterState,
) -> Result<(), Box<dyn std::error::Error>> {
    assert!(
        !state.outbound_from_b.is_empty(),
        "peer_b should send Opus RTP"
    );
    assert!(
        state
            .outbound_from_b
            .iter()
            .all(|(pt, _)| *pt == Pt::from(111)),
        "peer_b must select Opus (pt 111) over PCMU/CN, got {:?}",
        state
            .outbound_from_b
            .iter()
            .map(|(pt, _)| *pt)
            .collect::<Vec<_>>()
    );
    assert_eq!(state.decoded_on_b, 0, "PCMU/CN packets must not be decoded");
    assert!(
        peer_b.snapshot_levels_and_decay().remote_levels.is_empty(),
        "PCMU/CN packets must not produce spurious VU updates"
    );
    let mut dec_a = OpusDecoder::new_mono()?;
    let mut decoded_a = Vec::new();
    for (_, payload) in &state.outbound_from_b {
        decoded_a.extend_from_slice(&dec_a.decode_packet(payload)?);
    }
    assert!(rms_vu_level(&decoded_a) > 0.25);
    Ok(())
}

fn setup_pcmu_cn_opus_loopback(
    now: Instant,
) -> Result<(Rtc, VoicePeer, u32), Box<dyn std::error::Error>> {
    init_test_tracing();
    let mut rtc_a = build_pcmu_cn_opus_rtc("127.0.0.1:43001".parse()?, now)?;
    let mut changes = rtc_a.sdp_api();
    let mid_a = changes.add_media(MediaKind::Audio, Direction::SendRecv, None, None, None);
    let (offer, pending_a) = changes.apply().ok_or("expected SDP offer")?;
    let offer_sdp = offer.to_sdp_string();
    assert!(
        offer_sdp.contains("m=audio 9 UDP/TLS/RTP/SAVPF 0 13 111")
            || (offer_sdp.find("PCMU/8000") < offer_sdp.find("opus/48000")
                && offer_sdp.find("CN/8000") < offer_sdp.find("opus/48000")),
        "offer must list PCMU and CN before Opus:\n{offer_sdp}"
    );

    let mut rtc_b = build_pcmu_cn_opus_rtc("127.0.0.1:43002".parse()?, now)?;
    let answer = rtc_b.sdp_api().accept_offer(offer)?;
    rtc_a.sdp_api().accept_answer(pending_a, answer)?;

    let ssrc_a = 300_003_u32;
    rtc_a
        .direct_api()
        .declare_stream_tx(Ssrc::from(ssrc_a), None, mid_a, Some("a".into()));

    let mut peer_b = VoicePeer::from_rtc(rtc_b, None, false)?;
    peer_b.apply_sources_added(&source_update(vec![source_content(
        "audio",
        vec![sample_audio_source(ssrc_a, "ep_pcmu")],
    )]));
    Ok((rtc_a, peer_b, ssrc_a))
}

fn build_pcmu_cn_opus_rtc(
    addr: SocketAddr,
    now: Instant,
) -> Result<Rtc, Box<dyn std::error::Error>> {
    let mut rtc = RtcConfig::new()
        .set_rtp_mode(true)
        .clear_codecs()
        .enable_pcmu(true, false)
        .enable_comfort_noise(true)
        .enable_opus(true, false)
        .build(now);
    rtc.add_local_candidate(Candidate::host(addr, "udp")?);
    Ok(rtc)
}

fn pump_codec_filter_step(
    rtc_a: &mut Rtc,
    peer_b: &mut VoicePeer,
    state: &mut CodecFilterState,
    now: Instant,
) {
    while let Ok(output) = rtc_a.poll_output() {
        match output {
            Output::Transmit(tx) => {
                peer_b.handle_receive(tx.source, tx.destination, &tx.contents, now);
            }
            Output::Event(Event::Connected) => state.a_connected = true,
            Output::Event(Event::RtpPacket(pkt)) if !pkt.payload.is_empty() => {
                state
                    .outbound_from_b
                    .push((pkt.header.payload_type, pkt.payload.to_vec()));
            }
            Output::Timeout(_) => break,
            Output::Event(_) => {}
        }
    }
    while let Some(out) = peer_b.poll_step() {
        match out {
            PeerOutput::Transmit {
                source,
                destination,
                contents,
            } => {
                if let Ok(recv) = Receive::new(Protocol::Udp, source, destination, &contents) {
                    let _ = rtc_a.handle_input(Input::Receive(now, recv));
                }
            }
            PeerOutput::DecodedAudio { .. } => state.decoded_on_b += 1,
            PeerOutput::Timeout(_) => break,
            PeerOutput::StateChanged(_)
            | PeerOutput::DominantSpeakerChanged(_)
            | PeerOutput::EncodedVideo(_)
            | PeerOutput::KeyframeRequested => {}
        }
    }
    let _ = rtc_a.handle_input(Input::Timeout(now));
    peer_b.handle_timeout(now);
}

fn sample_jingle_offer() -> JingleOffer {
    JingleOffer {
        iq_id: "j1".to_owned(),
        from: "room@muc.example.org/focus".to_owned(),
        sid: "sid-loop-1".to_owned(),
        initiator: "room@muc.example.org/focus".to_owned(),
        bundle_group: vec!["audio".to_owned()],
        contents: vec![JingleContent {
            name: "audio".to_owned(),
            creator: "initiator".to_owned(),
            senders: "both".to_owned(),
            media: "audio".to_owned(),
            rtcp_mux: true,
            payload_types: vec![JinglePayloadType {
                id: 111,
                name: "opus".to_owned(),
                clockrate: 48_000,
                channels: Some(2),
                parameters: vec![("minptime".to_owned(), "10".to_owned())],
                rtcp_fb: vec![("transport-cc".to_owned(), None)],
            }],
            header_exts: vec![JingleHeaderExt {
                id: 1,
                uri: "urn:ietf:params:rtp-hdrext:ssrc-audio-level".to_owned(),
            }],
            sources: vec![JingleSource {
                ssrc: 123_456,
                cname: Some("jvb".to_owned()),
                msid: Some("peer1 a0".to_owned()),
                endpoint_id: Some("peer1".to_owned()),
            }],
            transport: sample_transport(),
        }],
    }
}

fn sample_transport() -> JingleTransport {
    JingleTransport {
        ufrag: "ufrag1234".to_owned(),
        pwd: "password1234567890123456".to_owned(),
        candidates: vec![JingleCandidate {
            foundation: "1".to_owned(),
            component: 1,
            protocol: "udp".to_owned(),
            priority: 2_130_706_431,
            ip: "127.0.0.1".to_owned(),
            port: 443,
            cand_type: "host".to_owned(),
            generation: 0,
            rel_addr: None,
            rel_port: None,
        }],
        fingerprint: Some(JingleFingerprint {
            hash: "sha-256".to_owned(),
            setup: "actpass".to_owned(),
            value: "00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF".to_owned(),
        }),
        sctpmap: None,
        colibri_ws_url: None,
    }
}

fn sample_multi_content_jingle_offer() -> JingleOffer {
    let mut offer = sample_jingle_offer();
    offer.bundle_group = vec!["audio".to_owned(), "video".to_owned(), "data".to_owned()];
    offer.contents.push(JingleContent {
        name: "video".to_owned(),
        creator: "initiator".to_owned(),
        senders: "both".to_owned(),
        media: "video".to_owned(),
        rtcp_mux: true,
        payload_types: vec![JinglePayloadType {
            id: 100,
            name: "VP8".to_owned(),
            clockrate: 90_000,
            channels: None,
            parameters: Vec::new(),
            rtcp_fb: vec![("nack".to_owned(), None)],
        }],
        header_exts: vec![JingleHeaderExt {
            id: 2,
            uri: "http://www.webrtc.org/experiments/rtp-hdrext/abs-send-time".to_owned(),
        }],
        sources: vec![JingleSource {
            ssrc: 654_321,
            cname: Some("jvb".to_owned()),
            msid: Some("peer1 v0".to_owned()),
            endpoint_id: Some("peer1".to_owned()),
        }],
        transport: sample_transport(),
    });
    let mut data_transport = sample_transport();
    data_transport.sctpmap = Some(JingleSctpMap {
        port: 5000,
        protocol: "webrtc-datachannel".to_owned(),
        streams: Some(1024),
    });
    offer.contents.push(JingleContent {
        name: "data".to_owned(),
        creator: "initiator".to_owned(),
        senders: "both".to_owned(),
        media: String::new(),
        rtcp_mux: false,
        payload_types: Vec::new(),
        header_exts: Vec::new(),
        sources: Vec::new(),
        transport: data_transport,
    });
    offer
}

#[test]
fn colibri_datachannel_sends_constraints_and_emits_dominant_speaker()
-> Result<(), Box<dyn std::error::Error>> {
    let mut now = Instant::now();
    let jvb_addr: SocketAddr = "127.0.0.1:46010".parse()?;
    let client_addr: SocketAddr = "127.0.0.1:46011".parse()?;

    let mut jvb = RtcConfig::new().build(now);
    jvb.add_local_candidate(Candidate::host(jvb_addr, "udp")?);
    let mut change = jvb.sdp_api();
    let _audio_mid = change.add_media(MediaKind::Audio, Direction::SendRecv, None, None, None);
    let jvb_cid = change.add_channel("colibri".to_owned());
    let (sdp_offer, pending) = change
        .apply()
        .ok_or("expected SDP offer with colibri channel")?;

    let mut client_rtc = RtcConfig::new().set_rtp_mode(true).build(now);
    client_rtc.add_local_candidate(Candidate::host(client_addr, "udp")?);
    let sdp_answer = client_rtc.sdp_api().accept_offer(sdp_offer)?;
    jvb.sdp_api().accept_answer(pending, sdp_answer)?;

    let mut peer = VoicePeer::from_rtc(client_rtc, None, true)?;
    peer.set_video_constraints(VideoConstraints::active(
        HD_VIDEO_MAX_HEIGHT,
        Some("ep-bob".to_owned()),
    ));

    let mut jvb_state = (false, None);
    let mut dominant_speaker = None;

    for _ in 0..80 {
        pump_colibri_peer(&mut peer, &mut jvb, now, &mut dominant_speaker)?;
        pump_colibri_jvb(&mut jvb, &mut peer, jvb_cid, now, &mut jvb_state)?;
        if jvb_state.1.is_some() && dominant_speaker.is_some() {
            break;
        }
        now += Duration::from_millis(20);
        peer.handle_timeout(now);
        jvb.handle_input(Input::Timeout(now))?;
    }

    let json = jvb_state
        .1
        .ok_or("expected ReceiverVideoConstraints over colibri")?;
    assert!(json.contains("ReceiverVideoConstraints"));
    assert!(json.contains("\"maxHeight\":360"));
    assert!(json.contains("ep-bob"));
    assert_eq!(dominant_speaker.as_deref(), Some("ep-bob"));
    Ok(())
}

/// Minimal valid RFC 6386 16×16 VP8 keyframe (all-zero bool-coded `DC_PRED` macroblock).
fn minimal_vp8_keyframe_16x16() -> Vec<u8> {
    let mut frame = vec![
        0x10, 0x04, 0x00, // 3-byte frame tag: keyframe, show_frame=1, first_part_size=32
        0x9d, 0x01, 0x2a, // VP8 keyframe start code
        0x10, 0x00, // width = 16
        0x10, 0x00, // height = 16
    ];
    frame.extend_from_slice(&[0_u8; 64]); // 32-byte partition 0 + 32-byte token partition
    frame
}

fn setup_vp8_loopback(
    now: Instant,
    video_ssrc: Ssrc,
) -> Result<(Rtc, VoicePeer, Pt), Box<dyn std::error::Error>> {
    init_test_tracing();
    let jvb_addr: SocketAddr = "127.0.0.1:46020".parse()?;
    let client_addr: SocketAddr = "127.0.0.1:46021".parse()?;
    let mut jvb = RtcConfig::new().set_rtp_mode(true).build(now);
    jvb.add_local_candidate(Candidate::host(jvb_addr, "udp")?);
    let mut change = jvb.sdp_api();
    let video_mid = change.add_media(MediaKind::Video, Direction::SendRecv, None, None, None);
    let (sdp_offer, pending) = change.apply().ok_or("expected video SDP offer")?;

    let mut client_rtc = RtcConfig::new().set_rtp_mode(true).build(now);
    client_rtc.add_local_candidate(Candidate::host(client_addr, "udp")?);
    let sdp_answer = client_rtc.sdp_api().accept_offer(sdp_offer)?;
    jvb.sdp_api().accept_answer(pending, sdp_answer)?;
    jvb.direct_api()
        .declare_stream_tx(video_ssrc, None, video_mid, Some("v0".into()));

    let mut peer = VoicePeer::from_rtc(client_rtc, None, true)?;
    peer.apply_sources_added(&JingleSourceUpdate {
        sid: "sid-v".to_owned(),
        contents: vec![JingleSourceContent {
            media: "video".to_owned(),
            sources: vec![JingleSource {
                ssrc: *video_ssrc,
                cname: Some("jvb".to_owned()),
                msid: Some("ep-carol v0".to_owned()),
                endpoint_id: Some("ep-carol".to_owned()),
            }],
        }],
    });
    let vp8_pt = jvb
        .codec_config()
        .params()
        .iter()
        .find(|p| p.spec().codec == Codec::Vp8)
        .map(str0m::format::PayloadParams::pt)
        .ok_or("expected VP8 payload type")?;
    Ok((jvb, peer, vp8_pt))
}

#[test]
fn vp8_video_rtp_loopback_decodes_frame_with_endpoint_attribution()
-> Result<(), Box<dyn std::error::Error>> {
    let mut now = Instant::now();
    let video_ssrc = Ssrc::from(777_888_u32);
    let (mut jvb, mut peer, vp8_pt) = setup_vp8_loopback(now, video_ssrc)?;
    let mut decoded = None;
    let mut jvb_connected = false;
    let mut sent = false;

    for _ in 0..80 {
        pump_video_loopback(&mut peer, &mut jvb, now, &mut decoded, &mut jvb_connected)?;
        if peer.is_connected() && jvb_connected && !sent {
            sent = send_split_vp8_keyframe(&mut jvb, video_ssrc, vp8_pt, now);
            assert!(sent, "expected video stream_tx");
        }
        if decoded.is_some() {
            break;
        }
        now += Duration::from_millis(20);
        peer.handle_timeout(now);
        jvb.handle_input(Input::Timeout(now))?;
    }

    let encoded = decoded.ok_or("expected reassembled VP8 video frame")?;
    assert_eq!(encoded.endpoint_id, "ep-carol");
    let mut dec = vp8_decoder::Decoder::new();
    let pic = dec
        .decode(&encoded.data)?
        .ok_or("expected decoded VP8 picture")?;
    let rgba = i420_to_rgba(&pic).ok_or("expected RGBA conversion")?;
    assert_eq!((pic.width, pic.height), (16, 16));
    assert_eq!(rgba.len(), 16 * 16 * 4);
    Ok(())
}

fn send_split_vp8_keyframe(jvb: &mut Rtc, ssrc: Ssrc, vp8_pt: Pt, now: Instant) -> bool {
    let keyframe = minimal_vp8_keyframe_16x16();
    let mid = keyframe.len() / 2;
    let mut pkt1 = vec![0x10_u8]; // S=1, PID=0
    pkt1.extend_from_slice(&keyframe[..mid]);
    let mut pkt2 = vec![0x00_u8]; // continuation
    pkt2.extend_from_slice(&keyframe[mid..]);
    if let Some(tx) = jvb.direct_api().stream_tx(&ssrc) {
        tx.write_rtp(RtpWrite::new(vp8_pt, SeqNo::from(1_u64), 90_000, now, pkt1));
        tx.write_rtp(RtpWrite::new(vp8_pt, SeqNo::from(2_u64), 90_000, now, pkt2).marker(true));
        return true;
    }
    false
}

fn pump_video_loopback(
    peer: &mut VoicePeer,
    jvb: &mut Rtc,
    now: Instant,
    decoded: &mut Option<kerm_meet_media::EncodedVideoFrame>,
    jvb_connected: &mut bool,
) -> Result<(), Box<dyn std::error::Error>> {
    drain_peer_video(peer, jvb, now, decoded)?;
    let mut jvb_packets = Vec::new();
    loop {
        match jvb.poll_output()? {
            Output::Transmit(tx) => {
                jvb_packets.push((tx.source, tx.destination, tx.contents.to_vec()));
            }
            Output::Event(Event::Connected) => *jvb_connected = true,
            Output::Timeout(_) => break,
            Output::Event(_) => {}
        }
    }
    for (src, dst, bytes) in jvb_packets {
        peer.handle_receive(src, dst, &bytes, now);
        drain_peer_video(peer, jvb, now, decoded)?;
    }
    Ok(())
}

fn drain_peer_video(
    peer: &mut VoicePeer,
    jvb: &mut Rtc,
    now: Instant,
    decoded: &mut Option<kerm_meet_media::EncodedVideoFrame>,
) -> Result<(), Box<dyn std::error::Error>> {
    while let Some(out) = peer.poll_step() {
        match out {
            PeerOutput::Transmit {
                source,
                destination,
                contents,
            } => {
                let recv = Receive::new(Protocol::Udp, source, destination, &contents)?;
                jvb.handle_input(Input::Receive(now, recv))?;
            }
            PeerOutput::EncodedVideo(frame) => *decoded = Some(frame),
            PeerOutput::Timeout(_) => break,
            PeerOutput::DecodedAudio { .. }
            | PeerOutput::StateChanged(_)
            | PeerOutput::DominantSpeakerChanged(_)
            | PeerOutput::KeyframeRequested => {}
        }
    }
    Ok(())
}

fn pump_colibri_peer(
    peer: &mut VoicePeer,
    jvb: &mut Rtc,
    now: Instant,
    dominant_speaker: &mut Option<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    while let Some(out) = peer.poll_step() {
        match out {
            PeerOutput::Transmit {
                source,
                destination,
                contents,
            } => {
                let recv = Receive::new(Protocol::Udp, source, destination, &contents)?;
                jvb.handle_input(Input::Receive(now, recv))?;
            }
            PeerOutput::DominantSpeakerChanged(ep) => *dominant_speaker = Some(ep),
            PeerOutput::Timeout(_) => break,
            PeerOutput::DecodedAudio { .. }
            | PeerOutput::StateChanged(_)
            | PeerOutput::EncodedVideo(_)
            | PeerOutput::KeyframeRequested => {}
        }
    }
    Ok(())
}

fn pump_colibri_jvb(
    jvb: &mut Rtc,
    peer: &mut VoicePeer,
    jvb_cid: str0m::channel::ChannelId,
    now: Instant,
    state: &mut (bool, Option<String>),
) -> Result<(), Box<dyn std::error::Error>> {
    loop {
        match jvb.poll_output()? {
            Output::Transmit(tx) => {
                peer.handle_receive(tx.source, tx.destination, &tx.contents, now);
            }
            Output::Event(Event::ChannelData(data)) if data.id == jvb_cid => {
                state.1 = Some(String::from_utf8_lossy(&data.data).into_owned());
            }
            Output::Event(Event::ChannelOpen(cid, _)) if cid == jvb_cid && !state.0 => {
                state.0 = true;
                if let Some(mut ch) = jvb.channel(cid) {
                    let msg = br#"{"colibriClass":"DominantSpeakerEndpointChangeEvent","dominantSpeakerEndpoint":"ep-bob"}"#;
                    let _ = ch.write(false, msg);
                }
            }
            Output::Timeout(_) => break,
            Output::Event(_) => {}
        }
    }
    Ok(())
}

#[test]
fn from_jingle_offer_negotiates_only_opus_and_vp8() -> Result<(), Box<dyn std::error::Error>> {
    let mut offer = sample_multi_content_jingle_offer();
    let video = offer
        .contents
        .iter_mut()
        .find(|c| c.media == "video")
        .ok_or("expected video content")?;
    video.payload_types = vec![
        JinglePayloadType {
            id: 41,
            name: "AV1".to_owned(),
            clockrate: 90_000,
            channels: None,
            parameters: Vec::new(),
            rtcp_fb: vec![("nack".to_owned(), None)],
        },
        JinglePayloadType {
            id: 100,
            name: "VP8".to_owned(),
            clockrate: 90_000,
            channels: None,
            parameters: Vec::new(),
            rtcp_fb: vec![("nack".to_owned(), None)],
        },
        JinglePayloadType {
            id: 101,
            name: "VP9".to_owned(),
            clockrate: 90_000,
            channels: None,
            parameters: Vec::new(),
            rtcp_fb: vec![("nack".to_owned(), None)],
        },
    ];

    let local_addr: SocketAddr = "127.0.0.1:46030".parse()?;
    let (_peer, answer) =
        VoicePeer::from_jingle_offer(&offer, local_addr, None, true, Instant::now())?;

    let video_answer = answer
        .contents
        .iter()
        .find(|c| c.media == "video")
        .ok_or("expected video content in answer")?;
    let video_codecs: Vec<&str> = video_answer
        .payload_types
        .iter()
        .map(|pt| pt.name.as_str())
        .collect();
    assert_eq!(video_codecs, vec!["VP8"]);
    Ok(())
}

#[test]
fn vp8_video_rtp_ignores_packets_after_source_remove() -> Result<(), Box<dyn std::error::Error>> {
    let mut now = Instant::now();
    let video_ssrc = Ssrc::from(777_889_u32);
    let (mut jvb, mut peer, vp8_pt) = setup_vp8_loopback(now, video_ssrc)?;
    let mut decoded = None;
    let mut jvb_connected = false;
    let mut removed = false;
    let mut sent = false;

    for _ in 0..80 {
        pump_video_loopback(&mut peer, &mut jvb, now, &mut decoded, &mut jvb_connected)?;
        if peer.is_connected() && jvb_connected && !removed {
            peer.apply_sources_removed(&JingleSourceUpdate {
                sid: "sid-v".to_owned(),
                contents: vec![JingleSourceContent {
                    media: "video".to_owned(),
                    sources: vec![JingleSource {
                        ssrc: *video_ssrc,
                        cname: None,
                        msid: Some("ep-carol v0".to_owned()),
                        endpoint_id: Some("ep-carol".to_owned()),
                    }],
                }],
            });
            removed = true;
            sent = send_split_vp8_keyframe(&mut jvb, video_ssrc, vp8_pt, now);
            assert!(sent, "expected video stream_tx");
        }
        now += Duration::from_millis(20);
        peer.handle_timeout(now);
        jvb.handle_input(Input::Timeout(now))?;
    }

    assert!(removed && sent);
    assert!(
        decoded.is_none(),
        "removed video SSRC must not decode or allocate a track"
    );
    Ok(())
}

#[test]
fn client_initiated_jvb_colibri_datachannel_opens_and_sends_constraints()
-> Result<(), Box<dyn std::error::Error>> {
    let now = Instant::now();
    let jvb_addr: SocketAddr = "127.0.0.1:46040".parse()?;
    let client_addr: SocketAddr = "127.0.0.1:46041".parse()?;

    // JVB offers audio + SCTP data channel (without opening any channel itself)
    let mut jvb = RtcConfig::new().build(now);
    jvb.add_local_candidate(Candidate::host(jvb_addr, "udp")?);
    let mut change = jvb.sdp_api();
    let _audio_mid = change.add_media(MediaKind::Audio, Direction::SendRecv, None, None, None);
    let _dummy_cid = change.add_channel("dummy".to_owned());
    let (sdp_offer, pending) = change.apply().ok_or("expected SDP offer")?;

    let mut client_rtc = RtcConfig::new()
        .clear_codecs()
        .enable_opus(true, false)
        .enable_vp8(true)
        .set_rtp_mode(true)
        .build(now);
    client_rtc.add_local_candidate(Candidate::host(client_addr, "udp")?);
    let sdp_answer = client_rtc.sdp_api().accept_offer(sdp_offer)?;
    jvb.sdp_api().accept_answer(pending, sdp_answer)?;

    let mut peer = VoicePeer::from_rtc(client_rtc, None, true)?;
    peer.enable_client_colibri_channel();
    peer.set_video_constraints(VideoConstraints::active(180, None));

    let [received_label, received_constraints] =
        drive_client_colibri_loopback(&mut peer, &mut jvb, now)?;

    assert_eq!(received_label.as_deref(), Some("JVB data channel"));
    assert!(
        received_constraints
            .as_deref()
            .is_some_and(|s| s.contains("\"maxHeight\":180")),
        "expected JVB to receive ReceiverVideoConstraints, got {received_constraints:?}"
    );
    Ok(())
}

fn drive_client_colibri_loopback(
    peer: &mut VoicePeer,
    jvb: &mut Rtc,
    mut now: Instant,
) -> Result<[Option<String>; 2], Box<dyn std::error::Error>> {
    let mut received_label = None;
    let mut received_constraints = None;
    for _ in 0..80 {
        while let Some(out) = peer.poll_step() {
            match out {
                PeerOutput::Transmit {
                    source,
                    destination,
                    contents,
                } => {
                    let recv = Receive::new(Protocol::Udp, source, destination, &contents)?;
                    jvb.handle_input(Input::Receive(now, recv))?;
                }
                PeerOutput::Timeout(_) => break,
                _ => {}
            }
        }
        loop {
            match jvb.poll_output()? {
                Output::Transmit(tx) => {
                    peer.handle_receive(tx.source, tx.destination, &tx.contents, now);
                }
                Output::Event(Event::ChannelOpen(_, label)) if label == "JVB data channel" => {
                    received_label = Some(label);
                }
                Output::Event(Event::ChannelData(data)) => {
                    let txt = String::from_utf8_lossy(&data.data).into_owned();
                    if txt.contains("ReceiverVideoConstraints") {
                        received_constraints = Some(txt);
                    }
                }
                Output::Timeout(_) => break,
                Output::Event(_) => {}
            }
        }
        if received_label.is_some() && received_constraints.is_some() {
            break;
        }
        now += Duration::from_millis(20);
        peer.handle_timeout(now);
        jvb.handle_input(Input::Timeout(now))?;
    }
    Ok([received_label, received_constraints])
}

#[test]
fn voice_peer_encodes_sends_vp8_and_handles_rtcp_pli_loopback()
-> Result<(), Box<dyn std::error::Error>> {
    let now = Instant::now();
    let jvb_addr: SocketAddr = "127.0.0.1:46050".parse()?;
    let client_addr: SocketAddr = "127.0.0.1:46051".parse()?;

    let mut jvb = RtcConfig::new()
        .clear_codecs()
        .enable_opus(true, false)
        .enable_vp8(true)
        .build(now);
    jvb.add_local_candidate(Candidate::host(jvb_addr, "udp")?);
    let mut change = jvb.sdp_api();
    let _audio_mid = change.add_media(MediaKind::Audio, Direction::SendRecv, None, None, None);
    let video_mid = change.add_media(MediaKind::Video, Direction::SendRecv, None, None, None);
    let (sdp_offer, pending) = change.apply().ok_or("expected SDP offer")?;

    let mut client_rtc = RtcConfig::new()
        .clear_codecs()
        .enable_opus(true, false)
        .enable_vp8(true)
        .set_rtp_mode(true)
        .build(now);
    client_rtc.add_local_candidate(Candidate::host(client_addr, "udp")?);
    let sdp_answer = client_rtc.sdp_api().accept_offer(sdp_offer)?;
    jvb.sdp_api().accept_answer(pending, sdp_answer)?;

    let mut peer = VoicePeer::from_rtc(client_rtc, None, true)?;
    let state = drive_vp8_tx_loopback(&mut peer, &mut jvb, video_mid, now)?;
    assert_eq!(state.decoded_dims, Some((160, 120)));
    assert!(
        state.pli_received,
        "expected VoicePeer to emit KeyframeRequested"
    );
    Ok(())
}

struct Vp8TxLoopbackState {
    video_mid: str0m::media::Mid,
    now: Instant,
    decoder: vp8_decoder::Decoder,
    pli_sent: bool,
    decoded_dims: Option<(u32, u32)>,
    pli_received: bool,
    vp8_rx_count: usize,
}

fn textured_rgba(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    let mut seed: u32 = 0x1234_5678;
    for _ in 0..(width * height) {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let r = u8::try_from((seed >> 24) & 0xFF).unwrap_or(0);
        let g = u8::try_from((seed >> 16) & 0xFF).unwrap_or(0);
        let b = u8::try_from((seed >> 8) & 0xFF).unwrap_or(0);
        out.extend_from_slice(&[r, g, b, 255]);
    }
    out
}

fn drive_vp8_tx_loopback(
    peer: &mut VoicePeer,
    jvb: &mut Rtc,
    video_mid: str0m::media::Mid,
    now: Instant,
) -> Result<Vp8TxLoopbackState, Box<dyn std::error::Error>> {
    let mut encoder = Vp8VideoEncoder::default();
    let rgba = textured_rgba(160, 120);
    let vp8 = encoder
        .encode_rgba(&rgba, 160, 120, true)?
        .ok_or("expected VP8 keyframe")?;
    assert!(
        vp8.len() > MAX_VP8_RTP_PAYLOAD,
        "expected multi-packet VP8 frame (> {MAX_VP8_RTP_PAYLOAD} B), got {} B",
        vp8.len()
    );
    let mut state = Vp8TxLoopbackState {
        video_mid,
        now,
        decoder: vp8_decoder::Decoder::new(),
        pli_sent: false,
        decoded_dims: None,
        pli_received: false,
        vp8_rx_count: 0,
    };

    wait_vp8_loopback_connected(peer, jvb, &mut state)?;

    // Privacy guard: muted video suppresses outbound VP8 RTP completely.
    assert_muted_vp8_suppressed(peer, jvb, &vp8, &mut state)?;

    // Unmuted multi-packet VP8 TX -> str0m fragmentation -> remote JVB reassembly + PLI.
    peer.set_video_muted(false);
    assert!(peer.send_vp8_frame(&vp8, state.now));
    for _ in 0..80 {
        advance_vp8_tick(peer, jvb, &mut state)?;
        if state.decoded_dims.is_some() && state.pli_received {
            break;
        }
    }

    // Re-muting after active video suppresses further outbound VP8 RTP.
    assert_muted_vp8_suppressed(peer, jvb, &vp8, &mut state)?;
    Ok(state)
}

fn wait_vp8_loopback_connected(
    peer: &mut VoicePeer,
    jvb: &mut Rtc,
    state: &mut Vp8TxLoopbackState,
) -> Result<(), Box<dyn std::error::Error>> {
    for _ in 0..80 {
        if peer.is_connected() {
            return Ok(());
        }
        advance_vp8_tick(peer, jvb, state)?;
    }
    Err("expected ICE/DTLS loopback to connect".into())
}

fn assert_muted_vp8_suppressed(
    peer: &mut VoicePeer,
    jvb: &mut Rtc,
    vp8: &[u8],
    state: &mut Vp8TxLoopbackState,
) -> Result<(), Box<dyn std::error::Error>> {
    peer.set_video_muted(true);
    let rx_before = state.vp8_rx_count;
    assert!(!peer.send_vp8_frame(vp8, state.now));
    for _ in 0..5 {
        advance_vp8_tick(peer, jvb, state)?;
    }
    assert_eq!(
        state.vp8_rx_count, rx_before,
        "muted peer must send zero VP8 RTP"
    );
    Ok(())
}

fn advance_vp8_tick(
    peer: &mut VoicePeer,
    jvb: &mut Rtc,
    state: &mut Vp8TxLoopbackState,
) -> Result<(), Box<dyn std::error::Error>> {
    pump_vp8_tx_step(peer, jvb, state)?;
    state.now += Duration::from_millis(20);
    peer.handle_timeout(state.now);
    jvb.handle_input(Input::Timeout(state.now))?;
    Ok(())
}

fn pump_vp8_tx_step(
    peer: &mut VoicePeer,
    jvb: &mut Rtc,
    state: &mut Vp8TxLoopbackState,
) -> Result<(), Box<dyn std::error::Error>> {
    let now = state.now;
    while let Some(out) = peer.poll_step() {
        match out {
            PeerOutput::Transmit {
                source,
                destination,
                contents,
            } => {
                let recv = Receive::new(Protocol::Udp, source, destination, &contents)?;
                jvb.handle_input(Input::Receive(now, recv))?;
            }
            PeerOutput::KeyframeRequested => state.pli_received = true,
            PeerOutput::Timeout(_) => break,
            _ => {}
        }
    }
    loop {
        match jvb.poll_output()? {
            Output::Transmit(tx) => {
                peer.handle_receive(tx.source, tx.destination, &tx.contents, now);
            }
            Output::Event(Event::MediaData(data)) if data.params.spec().codec == Codec::Vp8 => {
                state.vp8_rx_count += 1;
                if let Ok(Some(pic)) = state.decoder.decode(&data.data)
                    && i420_to_rgba(&pic).is_some()
                {
                    state.decoded_dims = Some((pic.width, pic.height));
                }
                if !state.pli_sent
                    && let Some(stream) = jvb.direct_api().stream_rx_by_mid(state.video_mid, None)
                {
                    stream.request_keyframe(str0m::media::KeyframeRequestKind::Pli);
                    state.pli_sent = true;
                }
            }
            Output::Timeout(_) => break,
            Output::Event(_) => {}
        }
    }
    Ok(())
}
