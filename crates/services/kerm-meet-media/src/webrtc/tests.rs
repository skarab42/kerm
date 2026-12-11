use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};

use kerm_meet_rt::{JingleSource, JingleSourceContent, JingleSourceUpdate};
use str0m::{
    Candidate, Event, Input, Output, Rtc, RtcConfig,
    media::{Direction, MediaKind},
    net::{Protocol, Receive},
};

use super::{PeerOutput, VoicePeer};
use crate::colibri::VideoConstraints;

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
    peer.colibri.mark_pending_open();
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

fn source_content(media: &str, sources: Vec<JingleSource>) -> JingleSourceContent {
    JingleSourceContent {
        media: media.to_owned(),
        sources,
    }
}

fn jingle_source(ssrc: u32, ep: &str) -> JingleSource {
    JingleSource {
        ssrc,
        cname: None,
        msid: None,
        endpoint_id: Some(ep.to_owned()),
    }
}

#[test]
fn video_source_remove_ignores_unregistered_ssrc_without_dropping_audio_stream()
-> Result<(), Box<dyn std::error::Error>> {
    let now = Instant::now();
    let mut jvb = RtcConfig::new().set_rtp_mode(true).build(now);
    jvb.add_local_candidate(Candidate::host("127.0.0.1:46042".parse()?, "udp")?);
    let mut change = jvb.sdp_api();
    let audio_mid = change.add_media(MediaKind::Audio, Direction::SendRecv, None, None, None);
    let _video_mid = change.add_media(MediaKind::Video, Direction::SendRecv, None, None, None);
    let (sdp_offer, pending) = change.apply().ok_or("expected SDP offer")?;

    let mut client_rtc = RtcConfig::new().set_rtp_mode(true).build(now);
    client_rtc.add_local_candidate(Candidate::host("127.0.0.1:46043".parse()?, "udp")?);
    let sdp_answer = client_rtc.sdp_api().accept_offer(sdp_offer)?;
    jvb.sdp_api().accept_answer(pending, sdp_answer)?;

    let mut peer = VoicePeer::from_rtc(client_rtc, Some(audio_mid), true)?;
    let (audio_ssrc, video_ssrc) = (111_222_u32, 333_444_u32);
    peer.apply_sources_added(&JingleSourceUpdate {
        sid: "sid-u".to_owned(),
        contents: vec![
            source_content("audio", vec![jingle_source(audio_ssrc, "ep-a")]),
            source_content("video", vec![jingle_source(video_ssrc, "ep-v")]),
        ],
    });
    assert!(
        peer.rtc
            .direct_api()
            .stream_rx(&audio_ssrc.into())
            .is_some()
    );

    // Removing audio_ssrc under "video" must NOT remove the registered audio stream_rx.
    peer.apply_sources_removed(&JingleSourceUpdate {
        sid: "sid-u".to_owned(),
        contents: vec![source_content(
            "video",
            vec![
                jingle_source(audio_ssrc, "ep-a"),
                jingle_source(video_ssrc, "ep-v"),
            ],
        )],
    });

    assert!(
        peer.rtc
            .direct_api()
            .stream_rx(&audio_ssrc.into())
            .is_some()
    );
    assert!(peer.audio.ssrc_to_endpoint.contains_key(&audio_ssrc));
    assert!(!peer.video.ssrc_to_endpoint.contains_key(&video_ssrc));
    Ok(())
}
