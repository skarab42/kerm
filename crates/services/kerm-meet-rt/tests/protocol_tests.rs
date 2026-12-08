//! Protocol stanza encoding/decoding and validation tests for `kerm-meet-rt`.

use kerm_meet_rt::{
    DisplayName, EndpointId, MeetSessionConfig, RoomName, build_xmpp_ws_url,
    extract_room_from_input,
    xml::{
        IncomingStanza, LocalPresence, build_disco_info_result, build_groupchat_message,
        build_muc_presence, parse_stanza,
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
        "room@muc.kmeet.infomaniak.com",
        "kerm1234",
        "Alice <dev> & \"friends\"",
        LocalPresence {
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
        assert_eq!(offer.contents.len(), 2);
        assert_eq!(offer.contents[0].codecs, vec!["opus/48000"]);
        assert_eq!(offer.contents[1].codecs, vec!["VP8/90000"]);
    }
}

#[test]
fn redacts_jwt_in_session_config_debug_and_rejects_plaintext_ws_with_jwt() {
    let Ok(room) = RoomName::parse("standup-dev") else {
        return;
    };
    let Ok(nick) = DisplayName::parse("Alice") else {
        return;
    };
    let mut cfg = MeetSessionConfig::production(room.clone(), nick);
    assert!(format!("{cfg:?}").contains("jwt: None"));

    let secret_jwt = "eyJhbGciOiJIUzI1NiJ9.supersecret.sig";
    cfg.jwt = Some(secret_jwt.to_owned());
    let dbg = format!("{cfg:?}");
    assert!(dbg.contains("[REDACTED]"));
    assert!(!dbg.contains(secret_jwt));

    assert!(
        build_xmpp_ws_url(
            "ws://127.0.0.1:9000/xmpp-websocket",
            &room,
            Some(secret_jwt)
        )
        .is_err()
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
}
