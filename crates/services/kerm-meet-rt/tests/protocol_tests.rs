//! Protocol stanza encoding/decoding and validation tests for `kerm-meet-rt`.

use kerm_meet_rt::{
    DisplayName, EndpointId, JingleContent, JingleTransport, MediaFlags, MeetRtError,
    MeetSessionConfig, RoomName, build_xmpp_ws_url, extract_room_from_input,
    xml::{
        IncomingStanza, build_disco_info_result, build_groupchat_message, build_muc_presence,
        parse_stanza,
    },
};

#[test]
fn validates_rooms_urls_display_names_and_endpoint_ids() {
    assert_eq!(
        extract_room_from_input("https://kmeet.infomaniak.com/My-Room_42/")
            .ok()
            .as_ref()
            .map(RoomName::as_str),
        Some("my-room_42")
    );
    assert!(RoomName::parse("../etc/passwd").is_err());
    assert!(RoomName::parse("room with spaces").is_err());
    assert!(DisplayName::parse("Alice").is_ok());
    assert!(DisplayName::parse("bad\nname").is_err());
    assert!(EndpointId::parse("abcd1234").is_ok());
    assert!(EndpointId::parse("x").is_err());

    let room = RoomName::parse("standup-dev");
    assert!(room.is_ok());
    if let Ok(room) = room {
        let ws_url = build_xmpp_ws_url("wss://kmeet.infomaniak.com/xmpp-websocket", &room, None);
        assert_eq!(
            ws_url.ok().map(|u| u.to_string()).as_deref(),
            Some("wss://kmeet.infomaniak.com/xmpp-websocket?room=standup-dev")
        );
    }
}

#[test]
fn escapes_xml_special_characters_in_presence_and_chat() {
    let presence = build_muc_presence(
        "room@muc.kmeet.infomaniak.com/kerm1234",
        "Alice <dev> & \"friends\"",
        MediaFlags {
            audio_muted: false,
            video_muted: true,
            raised_hand: true,
        },
        true,
    );
    assert!(presence.contains("Alice &lt;dev&gt; &amp; &quot;friends&quot;"));
    assert!(presence.contains("<audiomuted>false</audiomuted>"));
    assert!(presence.contains("<jitsi_participant_raisedHand>1</jitsi_participant_raisedHand>"));

    let chat = build_groupchat_message("room@muc.kmeet.infomaniak.com", "1 < 2 & 3 > 0");
    assert!(chat.contains("<body>1 &lt; 2 &amp; 3 &gt; 0</body>"));
}

#[test]
fn parses_extdisco_and_redacts_turn_password_in_debug() {
    let xml = r"<iq from='kmeet.infomaniak.com' id='ext_1' type='result' xmlns='jabber:client'><services xmlns='urn:xmpp:extdisco:2'><service transport='tcp' host='coturn.infomaniak.com' port='443' username='u1' password='super-secret-password' type='turns'/></services></iq>";
    let parsed = parse_stanza(xml);
    assert!(matches!(parsed, IncomingStanza::ExtDiscoResult(_)));
    if let IncomingStanza::ExtDiscoResult(services) = parsed {
        assert_eq!(services.len(), 1);
        assert_eq!(services[0].host, "coturn.infomaniak.com");
        assert_eq!(services[0].port, 443);
        let dbg = format!("{:?}", services[0]);
        assert!(dbg.contains("[REDACTED]"));
        assert!(!dbg.contains("super-secret-password"));
    }

    let iq_err = r"<iq from='kmeet.infomaniak.com' id='ext_1' type='error' xmlns='jabber:client'><error type='cancel'><service-unavailable xmlns='urn:ietf:params:xml:ns:xmpp-stanzas'/></error></iq>";
    assert_eq!(
        parse_stanza(iq_err),
        IncomingStanza::IqError {
            id: "ext_1".to_owned(),
            message: "IQ error (id=ext_1)".to_owned(),
        }
    );
}

#[test]
fn parses_muc_presence_groupchat_disco_and_jingle_offer() {
    let presence_xml = r"<presence from='test@muc.kmeet.infomaniak.com/abcd1234' xmlns='jabber:client'><nick xmlns='http://jabber.org/protocol/nick'>Bob</nick><audiomuted>false</audiomuted><videomuted>true</videomuted><jitsi_participant_raisedHand>1</jitsi_participant_raisedHand><x xmlns='http://jabber.org/protocol/muc#user'><item role='moderator'/></x></presence>";
    let parsed_p = parse_stanza(presence_xml);
    assert!(matches!(parsed_p, IncomingStanza::Presence(_)));
    if let IncomingStanza::Presence(p) = parsed_p {
        assert_eq!(p.nick.as_deref(), Some("Bob"));
        assert_eq!(p.audio_muted, Some(false));
        assert_eq!(p.video_muted, Some(true));
        assert_eq!(p.raised_hand, Some(true));
        assert_eq!(p.role.as_deref(), Some("moderator"));
    }

    let chat_xml = r"<message from='test@muc.kmeet.infomaniak.com/abcd1234' type='groupchat' xmlns='jabber:client'><body>Hello room!</body></message>";
    let parsed_chat = parse_stanza(chat_xml);
    assert!(matches!(
        parsed_chat,
        IncomingStanza::GroupChatMessage { .. }
    ));
    if let IncomingStanza::GroupChatMessage { from, body } = parsed_chat {
        assert!(from.ends_with("/abcd1234"));
        assert_eq!(body, "Hello room!");
    }

    let disco_xml = r"<iq from='test@muc.kmeet.infomaniak.com/focus' id='d1' type='get' xmlns='jabber:client'><query xmlns='http://jabber.org/protocol/disco#info'/></iq>";
    let parsed_disco = parse_stanza(disco_xml);
    assert!(matches!(
        parsed_disco,
        IncomingStanza::DiscoInfoQuery { .. }
    ));
    if let IncomingStanza::DiscoInfoQuery { from, id } = parsed_disco {
        assert_eq!(id, "d1");
        assert!(build_disco_info_result(&from, &id).contains("urn:xmpp:jingle:1"));
    }

    let jingle_xml = r"<iq from='test@muc.kmeet.infomaniak.com/focus' id='j1' type='set' xmlns='jabber:client'><jingle action='session-initiate' initiator='test@muc.kmeet.infomaniak.com/focus' sid='sid42' xmlns='urn:xmpp:jingle:1'><content name='audio'><description media='audio' xmlns='urn:xmpp:jingle:apps:rtp:1'><payload-type id='111' name='opus' clockrate='48000'/></description><transport xmlns='urn:xmpp:jingle:transports:ice-udp:1'><candidate protocol='udp' ip='127.0.0.1' port='443'/><fingerprint hash='sha-256' setup='actpass'/></transport></content><content name='video'><description media='video' xmlns='urn:xmpp:jingle:apps:rtp:1'><payload-type id='100' name='VP8' clockrate='90000'/></description><transport xmlns='urn:xmpp:jingle:transports:ice-udp:1'><candidate protocol='udp' ip='127.0.0.1' port='443'/></transport></content></jingle></iq>";
    let parsed_jingle = parse_stanza(jingle_xml);
    assert!(matches!(parsed_jingle, IncomingStanza::JingleOffer(_)));
    if let IncomingStanza::JingleOffer(offer) = parsed_jingle {
        assert_eq!(offer.sid, "sid42");
        assert_eq!(offer.iq_id, "j1");
        assert_eq!(offer.contents.len(), 2);
        assert_eq!(offer.contents[0].payload_types.len(), 1);
        assert_eq!(offer.contents[0].payload_types[0].name, "opus");
        assert_eq!(offer.contents[0].payload_types[0].clockrate, 48_000);
        assert_eq!(offer.contents[1].payload_types.len(), 1);
        assert_eq!(offer.contents[1].payload_types[0].name, "VP8");
        assert_eq!(offer.contents[1].payload_types[0].clockrate, 90_000);
    }
}

#[test]
fn parses_rich_jingle_offer_sources_and_builds_session_accept() {
    use kerm_meet_rt::{JingleAnswer, xml::build_jingle_session_accept};

    let jingle_xml = r"<iq from='room@muc.kmeet.infomaniak.com/focus' id='j99' type='set' xmlns='jabber:client'><jingle action='session-initiate' initiator='room@muc.kmeet.infomaniak.com/focus' sid='sid99' xmlns='urn:xmpp:jingle:1'><content creator='initiator' name='audio' senders='both'><description media='audio' xmlns='urn:xmpp:jingle:apps:rtp:1'><payload-type channels='2' clockrate='48000' id='111' name='opus'><parameter name='minptime' value='10'/><rtcp-fb type='transport-cc' xmlns='urn:xmpp:jingle:apps:rtp:rtcp-fb:0'/></payload-type><rtp-hdrext id='1' uri='urn:ietf:params:rtp-hdrext:ssrc-audio-level' xmlns='urn:xmpp:jingle:apps:rtp:rtp-hdrext:0'/><rtcp-mux/><source ssrc='424242' xmlns='urn:xmpp:jingle:apps:rtp:ssma:0'><parameter name='cname' value='jvb'/><parameter name='msid' value='s1 t1'/><ssrc-info owner='room@muc.kmeet.infomaniak.com/peer1234' xmlns='http://jitsi.org/jitmeet'/></source></description><transport pwd='secretpwd' ufrag='ufr1' xmlns='urn:xmpp:jingle:transports:ice-udp:1'><candidate component='1' foundation='1' generation='0' ip='195.15.1.1' port='443' priority='2130706431' protocol='udp' type='host'/><fingerprint hash='sha-256' setup='actpass' xmlns='urn:xmpp:jingle:apps:dtls:0'>AA:BB:CC</fingerprint></transport></content><group semantics='BUNDLE' xmlns='urn:xmpp:jingle:apps:grouping:0'><content name='audio'/></group></jingle></iq>";

    let parsed = parse_stanza(jingle_xml);
    assert!(matches!(parsed, IncomingStanza::JingleOffer(_)));
    if let IncomingStanza::JingleOffer(offer) = parsed {
        assert_eq!(offer.bundle_group, vec!["audio"]);
        let audio = &offer.contents[0];
        assert!(audio.rtcp_mux);
        assert_eq!(audio.payload_types[0].id, 111);
        assert_eq!(audio.payload_types[0].channels, Some(2));
        assert_eq!(audio.header_exts.len(), 1);
        assert_eq!(audio.sources.len(), 1);
        assert_eq!(audio.sources[0].ssrc, 424_242);
        assert_eq!(audio.sources[0].endpoint_id.as_deref(), Some("peer1234"));
        assert_eq!(audio.transport.ufrag, "ufr1");
        assert_eq!(audio.transport.candidates.len(), 1);
        assert_eq!(
            audio
                .transport
                .fingerprint
                .as_ref()
                .map(|f| f.value.as_str()),
            Some("AA:BB:CC")
        );

        let answer = JingleAnswer {
            to: offer.from.clone(),
            sid: offer.sid.clone(),
            initiator: offer.initiator.clone(),
            responder: "me@kmeet.infomaniak.com/res".to_owned(),
            bundle_group: offer.bundle_group.clone(),
            contents: offer.contents,
        };
        let xml = build_jingle_session_accept("acc_1", &answer);
        assert!(xml.contains("action=\"session-accept\""));
        assert!(xml.contains("sid=\"sid99\""));
        assert!(xml.contains("AA:BB:CC"));
        assert!(xml.contains("semantics=\"BUNDLE\""));
    }

    let src_add = r"<iq from='room@muc.kmeet.infomaniak.com/focus' id='sa1' type='set' xmlns='jabber:client'><jingle action='source-add' sid='sid99' xmlns='urn:xmpp:jingle:1'><content name='audio'><description media='audio' xmlns='urn:xmpp:jingle:apps:rtp:1'><source ssrc='777777' xmlns='urn:xmpp:jingle:apps:rtp:ssma:0'><ssrc-info owner='room@muc.kmeet.infomaniak.com/bob99' xmlns='http://jitsi.org/jitmeet'/></source></description></content></jingle></iq>";
    let parsed_sa = parse_stanza(src_add);
    assert!(matches!(parsed_sa, IncomingStanza::JingleSourceAdd { .. }));
    if let IncomingStanza::JingleSourceAdd { update, .. } = parsed_sa {
        assert_eq!((update.sid.as_str(), update.contents.len()), ("sid99", 1));
        let src = &update.contents[0].sources[0];
        assert_eq!(
            (src.ssrc, src.endpoint_id.as_deref()),
            (777_777, Some("bob99"))
        );
    }
}

#[test]
fn parses_multi_content_source_add_preserving_per_content_media() {
    let xml = r"<iq from='room@muc.kmeet.infomaniak.com/focus' id='sa2' type='set' xmlns='jabber:client'><jingle action='source-add' sid='sid99' xmlns='urn:xmpp:jingle:1'><content name='video'><description media='video' xmlns='urn:xmpp:jingle:apps:rtp:1'><source ssrc='900001' xmlns='urn:xmpp:jingle:apps:rtp:ssma:0'><ssrc-info owner='room@muc.kmeet.infomaniak.com/carol' xmlns='http://jitsi.org/jitmeet'/></source></description></content><content name='audio'><description media='audio' xmlns='urn:xmpp:jingle:apps:rtp:1'><source ssrc='800001' xmlns='urn:xmpp:jingle:apps:rtp:ssma:0'><ssrc-info owner='room@muc.kmeet.infomaniak.com/carol' xmlns='http://jitsi.org/jitmeet'/></source></description></content></jingle></iq>";
    let parsed = parse_stanza(xml);
    assert!(matches!(parsed, IncomingStanza::JingleSourceAdd { .. }));
    if let IncomingStanza::JingleSourceAdd { update, .. } = parsed {
        assert_eq!(update.sid, "sid99");
        assert_eq!(update.contents.len(), 2);
        assert_eq!(update.contents[0].media, "video");
        assert_eq!(update.contents[0].sources.len(), 1);
        assert_eq!(update.contents[0].sources[0].ssrc, 900_001);
        assert_eq!(update.contents[1].media, "audio");
        assert_eq!(update.contents[1].sources.len(), 1);
        assert_eq!(update.contents[1].sources[0].ssrc, 800_001);
        assert_eq!(
            update.contents[1].sources[0].endpoint_id.as_deref(),
            Some("carol")
        );
        let audio_ssrcs: Vec<u32> = update.audio_sources().map(|s| s.ssrc).collect();
        assert_eq!(audio_ssrcs, vec![800_001]);
    }
}

#[test]
fn redacts_jwt_in_session_config_debug_and_rejects_plaintext_ws_with_jwt() -> Result<(), MeetRtError>
{
    let room = RoomName::parse("standup-dev")?;
    let nick = DisplayName::parse("Alice")?;
    let mut cfg = MeetSessionConfig::production(room.clone(), nick);
    assert!(format!("{cfg:?}").contains("jwt: None"));

    let secret_jwt = "eyJhbGciOiJIUzI1NiJ9.supersecret.sig";
    cfg.jwt = Some(secret_jwt.to_owned());
    let dbg = format!("{cfg:?}");
    assert!(dbg.contains("[REDACTED]"));
    assert!(!dbg.contains(secret_jwt));

    assert!(
        build_xmpp_ws_url(
            "ws://kmeet.infomaniak.com/xmpp-websocket",
            &room,
            Some(secret_jwt)
        )
        .is_err()
    );
    assert!(
        build_xmpp_ws_url(
            "ws://127.0.0.1:9000/xmpp-websocket",
            &room,
            Some(secret_jwt)
        )
        .is_ok()
    );
    assert!(build_xmpp_ws_url("ws://127.0.0.1:9000/xmpp-websocket", &room, None).is_ok());
    assert!(
        build_xmpp_ws_url(
            "wss://kmeet.infomaniak.com/xmpp-websocket",
            &room,
            Some(secret_jwt)
        )
        .is_ok()
    );
    Ok(())
}

#[test]
fn decodes_xml_entities_and_char_refs_in_groupchat_and_presence() {
    let chat_xml = concat!(
        "<message from='room@muc.kmeet.infomaniak.com/abcd1234' type='groupchat' xmlns='jabber:client'>",
        "<body>1 &lt; 2 &amp; 3 &gt; 0 &quot;ok&quot; &apos;y&apos; &#x2603;</body>",
        "</message>"
    );
    assert_eq!(
        parse_stanza(chat_xml),
        IncomingStanza::GroupChatMessage {
            from: "room@muc.kmeet.infomaniak.com/abcd1234".to_owned(),
            body: "1 < 2 & 3 > 0 \"ok\" 'y' \u{2603}".to_owned(),
        }
    );

    let presence_xml = concat!(
        "<presence from='room@muc.kmeet.infomaniak.com/abcd1234' xmlns='jabber:client'>",
        "<nick xmlns='http://jabber.org/protocol/nick'>Tom &amp; Jerry &lt;3</nick>",
        "</presence>"
    );
    let parsed_presence = parse_stanza(presence_xml);
    assert!(matches!(parsed_presence, IncomingStanza::Presence(_)));
    if let IncomingStanza::Presence(stanza) = parsed_presence {
        assert_eq!(stanza.nick.as_deref(), Some("Tom & Jerry <3"));
    }
}

#[test]
fn round_trips_escaped_groupchat_and_presence_stanzas() {
    let built_chat =
        build_groupchat_message("room@muc.kmeet.infomaniak.com", "A < B & C > D \"q\" 's'")
            .replace(
                "to=\"room@muc.kmeet.infomaniak.com\"",
                "from=\"room@muc.kmeet.infomaniak.com/me\"",
            );
    assert_eq!(
        parse_stanza(&built_chat),
        IncomingStanza::GroupChatMessage {
            from: "room@muc.kmeet.infomaniak.com/me".to_owned(),
            body: "A < B & C > D \"q\" 's'".to_owned(),
        }
    );

    let built_presence = build_muc_presence(
        "room@muc.kmeet.infomaniak.com/kerm1234",
        "Alice <dev> & \"friends\" 'ok'",
        MediaFlags {
            audio_muted: false,
            video_muted: true,
            raised_hand: false,
        },
        false,
    )
    .replace(
        "to=\"room@muc.kmeet.infomaniak.com/kerm1234\"",
        "from=\"room@muc.kmeet.infomaniak.com/kerm1234\"",
    );
    assert!(
        built_presence.contains("<jitsi_participant_codecList>vp8</jitsi_participant_codecList>")
    );
    let parsed_built = parse_stanza(&built_presence);
    assert!(matches!(parsed_built, IncomingStanza::Presence(_)));
    if let IncomingStanza::Presence(stanza) = parsed_built {
        assert_eq!(
            stanza.nick.as_deref(),
            Some("Alice <dev> & \"friends\" 'ok'")
        );
    }
    assert!(
        built_presence.contains("<jitsi_participant_codecList>vp8</jitsi_participant_codecList>")
    );
}

#[test]
fn parses_jitsi_source_info_json_in_muc_presence() {
    let xml = r#"<presence from="room@muc.kmeet.infomaniak.com/c4f6b7e3">
        <nick xmlns="http://jabber.org/protocol/nick">skarab</nick>
        <SourceInfo>{"c4f6b7e3-a0":{"muted":true},"c4f6b7e3-v0":{"muted":false,"videoType":"camera"}}</SourceInfo>
    </presence>"#;
    let parsed = parse_stanza(xml);
    assert!(matches!(parsed, IncomingStanza::Presence(_)));
    if let IncomingStanza::Presence(stanza) = parsed {
        assert_eq!(stanza.nick.as_deref(), Some("skarab"));
        assert_eq!(stanza.audio_muted, Some(true));
        assert_eq!(stanza.video_muted, Some(false));
    }
}

#[test]
fn parses_colibri_websocket_url_from_jingle_transport() {
    let xml = r#"<iq from="room@muc.kmeet.infomaniak.com/focus" id="j1" type="set">
        <jingle action="session-initiate" initiator="room@muc.kmeet.infomaniak.com/focus" sid="sid-ws" xmlns="urn:xmpp:jingle:1">
            <content creator="initiator" name="audio">
                <description media="audio" xmlns="urn:xmpp:jingle:apps:rtp:1"/>
                <transport ufrag="u1" pwd="p1" xmlns="urn:xmpp:jingle:transports:ice-udp:1">
                    <web-socket xmlns="http://jitsi.org/protocol/colibri" url="wss://kmeet.infomaniak.com/colibri-ws/node1/abc"/>
                </transport>
            </content>
        </jingle>
    </iq>"#;
    let parsed = parse_stanza(xml);
    assert!(matches!(parsed, IncomingStanza::JingleOffer(_)));
    if let IncomingStanza::JingleOffer(offer) = parsed {
        assert_eq!(
            offer.colibri_ws_url(),
            Some("wss://kmeet.infomaniak.com/colibri-ws/node1/abc")
        );
    }
}

#[test]
fn parses_jitsi_json_encoded_sources_in_session_initiate_and_source_add() {
    let offer_xml = r#"<iq from="room@muc.kmeet.infomaniak.com/focus" id="j2" type="set">
        <jingle action="session-initiate" initiator="room@muc.kmeet.infomaniak.com/focus" sid="sid-js" xmlns="urn:xmpp:jingle:1">
            <content creator="initiator" name="audio"><description media="audio" xmlns="urn:xmpp:jingle:apps:rtp:1"/></content>
            <content creator="initiator" name="video"><description media="video" xmlns="urn:xmpp:jingle:apps:rtp:1"/></content>
            <json-message xmlns="http://jitsi.org/jitmeet">{&quot;sources&quot;:{&quot;jvb&quot;:[[{&quot;s&quot;:74484605,&quot;n&quot;:&quot;jvb-v0&quot;,&quot;m&quot;:&quot;mixedmslabel mixedlabelvideo0&quot;}],[],[{&quot;s&quot;:2382831046,&quot;n&quot;:&quot;jvb-a0&quot;,&quot;m&quot;:&quot;mixedmslabel mixedlabelaudio0&quot;}]]}}</json-message>
        </jingle>
    </iq>"#;
    let parsed_offer = parse_stanza(offer_xml);
    assert!(matches!(parsed_offer, IncomingStanza::JingleOffer(_)));
    if let IncomingStanza::JingleOffer(offer) = parsed_offer {
        let video = offer.contents.iter().find(|c| c.media == "video");
        let audio = offer.contents.iter().find(|c| c.media == "audio");
        assert_eq!(video.map(|c| c.sources[0].ssrc), Some(74_484_605));
        assert_eq!(
            video.and_then(|c| c.sources[0].endpoint_id.as_deref()),
            Some("jvb")
        );
        assert_eq!(audio.map(|c| c.sources[0].ssrc), Some(2_382_831_046));
    }

    let add_xml = r#"<iq from="room@muc.kmeet.infomaniak.com/focus" id="j3" type="set">
        <jingle action="source-add" sid="sid-js" xmlns="urn:xmpp:jingle:1">
            <json-message xmlns="http://jitsi.org/jitmeet">{&quot;sources&quot;:{&quot;1e323a79&quot;:[[{&quot;s&quot;:2037715835,&quot;n&quot;:&quot;1e323a79-v0&quot;,&quot;m&quot;:&quot;1e323a79-video-0-1 track1&quot;}],[],[{&quot;s&quot;:380007102,&quot;n&quot;:&quot;1e323a79-a0&quot;,&quot;m&quot;:&quot;1e323a79-audio-0-1 track2&quot;}]]}}</json-message>
        </jingle>
    </iq>"#;
    let parsed_add = parse_stanza(add_xml);
    assert!(matches!(parsed_add, IncomingStanza::JingleSourceAdd { .. }));
    if let IncomingStanza::JingleSourceAdd { update, .. } = parsed_add {
        let v: Vec<_> = update.video_sources().collect();
        let a: Vec<_> = update.audio_sources().collect();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].ssrc, 2_037_715_835);
        assert_eq!(v[0].endpoint_id.as_deref(), Some("1e323a79"));
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].ssrc, 380_007_102);
    }
}

#[test]
fn jingle_content_effective_media_prefers_media_over_name() {
    let explicit = JingleContent {
        name: "0".to_owned(),
        creator: "initiator".to_owned(),
        senders: "both".to_owned(),
        media: "video".to_owned(),
        rtcp_mux: true,
        payload_types: Vec::new(),
        header_exts: Vec::new(),
        sources: Vec::new(),
        transport: JingleTransport::default(),
    };
    assert_eq!(explicit.effective_media(), "video");
    assert!(explicit.is_media("video"));
    assert!(!explicit.is_media("0"));

    let fallback = JingleContent {
        name: "audio".to_owned(),
        media: String::new(),
        ..explicit
    };
    assert_eq!(fallback.effective_media(), "audio");
    assert!(fallback.is_media("audio"));
    assert!(!fallback.is_media("video"));
    assert!(!fallback.is_data());
}

#[test]
fn jingle_content_is_data_and_offer_has_sctp_classify_consistently() {
    use kerm_meet_rt::{JingleOffer, JingleSctpMap};

    let make = |name: &str, media: &str| JingleContent {
        name: name.to_owned(),
        creator: "initiator".to_owned(),
        senders: "both".to_owned(),
        media: media.to_owned(),
        rtcp_mux: true,
        payload_types: Vec::new(),
        header_exts: Vec::new(),
        sources: Vec::new(),
        transport: JingleTransport::default(),
    };

    let audio_empty = make("audio", "");
    assert!(!audio_empty.is_data());
    assert!(make("data", "").is_data());
    assert!(make("data", "application").is_data());
    assert!(make("ch", "data").is_data());

    let mut with_sctp = make("audio", "");
    with_sctp.transport.sctpmap = Some(JingleSctpMap {
        port: 5000,
        protocol: "webrtc-datachannel".to_owned(),
        streams: Some(1024),
    });
    assert!(with_sctp.is_data());

    let offer = JingleOffer {
        iq_id: "i1".to_owned(),
        from: "room@muc.example.org/focus".to_owned(),
        sid: "s1".to_owned(),
        initiator: "room@muc.example.org/focus".to_owned(),
        bundle_group: vec!["audio".to_owned()],
        contents: vec![audio_empty],
    };
    assert!(!offer.has_sctp());
    assert!(
        JingleOffer {
            contents: vec![with_sctp],
            ..offer
        }
        .has_sctp()
    );
}

#[test]
fn parses_message_error_stanzas() {
    let with_text = concat!(
        "<message from='room@muc.kmeet.infomaniak.com' type='error' xmlns='jabber:client'>",
        "<body>hello</body>",
        "<error type='modify'>",
        "<not-acceptable xmlns='urn:ietf:params:xml:ns:xmpp-stanzas'/>",
        "<text xmlns='urn:ietf:params:xml:ns:xmpp-stanzas'>messages not allowed</text>",
        "</error></message>"
    );
    assert_eq!(
        parse_stanza(with_text),
        IncomingStanza::MessageError {
            body: Some("hello".to_owned()),
            reason: "messages not allowed".to_owned(),
        }
    );

    let condition_only = concat!(
        "<message from='room@muc.kmeet.infomaniak.com' type='error' xmlns='jabber:client'>",
        "<body>retry &amp; test</body>",
        "<error type='auth'>",
        "<forbidden xmlns='urn:ietf:params:xml:ns:xmpp-stanzas'/>",
        "</error></message>"
    );
    assert_eq!(
        parse_stanza(condition_only),
        IncomingStanza::MessageError {
            body: Some("retry & test".to_owned()),
            reason: "forbidden".to_owned(),
        }
    );

    let without_body = concat!(
        "<message from='room@muc.kmeet.infomaniak.com' type='error' xmlns='jabber:client'>",
        "<error type='cancel'>",
        "<not-acceptable xmlns='urn:ietf:params:xml:ns:xmpp-stanzas'/>",
        "</error></message>"
    );
    assert_eq!(
        parse_stanza(without_body),
        IncomingStanza::MessageError {
            body: None,
            reason: "not-acceptable".to_owned(),
        }
    );
}
