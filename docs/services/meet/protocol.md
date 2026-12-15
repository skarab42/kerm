# `kerm-meet` Signaling & Media Protocol Specification

Standalone technical reference for `kerm-meet-rt` and `kerm-meet`, verified against live server probes.

The target video-conferencing backend is a **Jitsi Meet** stack (Prosody XMPP + Jicofo + Jitsi Videobridge (JVB) + Coturn) with P2P disabled (`config.p2p.enabled = false`), meaning **all calls route through JVB** over standard WebRTC (ICE + DTLS-SRTP + SCTP DataChannel).

---

## 1. Public Configuration & Endpoints

| Resource | Endpoint | Notes |
| --- | --- | --- |
| Client config | `GET https://kmeet.infomaniak.com/config.js` | Exposes XMPP domain, MUC host, WebSocket URL, codec order, and simulcast bounds. |
| 10-digit code lookup | `GET https://welcome.infomaniak.com/api/components/meet/conference/code/{digits}` | Public endpoint resolving a 10-digit kMeet code (e.g. `123-4567-890`) to `{ result: "success", data: { hostname, name } }`. |
| Profile auto-nick | `GET https://api.infomaniak.com/2/profile` | Optional lobby prefill (`data.display_name`, fallback `first_name` + `last_name`) when `--nick` and `[meet] nick` are unset and `SecretStore::resolve_token("meet")` finds a token (non-blocking 3 s timeout, never overwrites user input). |
| XMPP WebSocket | `wss://kmeet.infomaniak.com/xmpp-websocket?room=<room>` | RFC 7395 XMPP-over-WebSocket (`Sec-WebSocket-Protocol: xmpp`). |
| XMPP Domain | `kmeet.infomaniak.com` | Target `to` attribute in `<open>`. |
| MUC Domain | `muc.kmeet.infomaniak.com` | Room JID: `<room>@muc.kmeet.infomaniak.com`. |
| Focus (Jicofo) | `focus.kmeet.infomaniak.com` | Conference allocation & Jingle signaling coordinator. |
| TURN/STUN Discovery | XEP-0215 (`urn:xmpp:extdisco:2`) | Returns short-lived `turns` TCP:443 credentials (e.g. `coturn.infomaniak.com:443`). |

---

## 2. Signaling Handshake (Verified Wire Sequence)

### 2.1 Stream Open & SASL Authentication

1. Connect WebSocket to `wss://kmeet.infomaniak.com/xmpp-websocket?room=<room>` with subprotocol `xmpp`.
2. Send RFC 7395 `<open>`:
   ```xml
   <open to="kmeet.infomaniak.com" version="1.0" xmlns="urn:ietf:params:xml:ns:xmpp-framing"/>
   ```
3. Server responds with `<open>` and `<stream:features>` advertising `<mechanism>ANONYMOUS</mechanism>` (for open/ad-hoc rooms; authenticated rooms read an ephemeral `KERM_MEET_JWT` environment variable once at startup into `BearerToken`, pass it as `?token=<jwt>` over `wss://` only for the initial room join, clear it on leave, and redact it from logs and `Debug` output). `kerm-meet` also accepts `--subject <title>` (human-readable header/footer room title) and `--from-chat` (subtle `← kerm-chat` return badge).
4. Authenticate via SASL:
   ```xml
   <auth mechanism="ANONYMOUS" xmlns="urn:ietf:params:xml:ns:xmpp-sasl"/>
   ```
5. On `<success xmlns='urn:ietf:params:xml:ns:xmpp-sasl'/>`, restart the stream with a second `<open>` and wait for `<stream:features>` advertising `<bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'><required/></bind>`.
6. Bind a resource:
   ```xml
   <iq id="bind_1" type="set" xmlns="jabber:client">
     <bind xmlns="urn:ietf:params:xml:ns:xmpp-bind"/>
   </iq>
   ```
   Server returns the assigned full JID (`<uuid>@kmeet.infomaniak.com/<resource>`).

### 2.2 External Services Discovery (Optional TURN/STUN)

```xml
<iq id="ext_1" to="kmeet.infomaniak.com" type="get" xmlns="jabber:client">
  <services xmlns="urn:xmpp:extdisco:2"/>
</iq>
```

Server replies with temporary `turns` relay credentials (`host`, `port`, `transport="tcp"`, `username`, `password`, `expires`). Never log or persist TURN credentials. Discovery is optional: after conference allocation, the client waits up to a bounded discovery timeout (`extdisco_timeout`, default 1.5 s) for `ext_1` before joining the MUC, and continues without a relay if the server rejects `ext_1` with an IQ error or does not reply in time.

### 2.3 Conference Allocation (Jicofo)

Send a conference allocation IQ to `focus.kmeet.infomaniak.com`:

```xml
<iq id="conf_1" to="focus.kmeet.infomaniak.com" type="set" xmlns="jabber:client">
  <conference xmlns="http://jitsi.org/protocol/focus" room="<room>@muc.kmeet.infomaniak.com">
    <property name="openBridgeChannel" value="true"/>
  </conference>
</iq>
```

Server replies with `type="result"` and `ready="true"` (plus conference properties such as `authentication`, `visitors-supported`, `sipGatewayEnabled`).

### 2.4 MUC Join & Capability Advertisement (`disco#info`)

1. Send MUC join presence to `<room>@muc.kmeet.infomaniak.com/<endpoint_id>`:
   ```xml
   <presence to="<room>@muc.kmeet.infomaniak.com/<endpoint_id>" xmlns="jabber:client">
     <x xmlns="http://jabber.org/protocol/muc"/>
     <nick xmlns="http://jabber.org/protocol/nick">Display Name</nick>
     <audiomuted>true</audiomuted>
     <videomuted>true</videomuted>
     <jitsi_participant_codecList>vp8</jitsi_participant_codecList>
     <c xmlns="http://jabber.org/protocol/caps" hash="sha-1" node="http://jitsi.org/jitsimeet" ver="kerm1"/>
   </presence>
   ```
2. Room presence stanzas deliver participant list, `<nick>`, `<audiomuted>`, `<videomuted>`, `<jitsi_participant_raisedHand>`, and `<message type="groupchat">` delivers in-room text chat. Rejected `<message type="error">` stanzas (as well as local command-queue send failures) emit `MeetEvent::MessageSendFailed`, surfacing a localized error banner and restoring the failed message into an empty composer for immediate retry.
3. The client reports a successful join and records the room in recents after the room echoes the local occupant's presence with MUC user status 110. A rejected join or missing confirmation produces a typed signaling event that the app presents in the selected language. After confirmation, the client advertises any microphone, camera, or hand preference changes made while waiting. [XEP-0045](https://xmpp.org/extensions/xep-0045.html#enter-pres)
4. Jicofo queries `<query xmlns="http://jabber.org/protocol/disco#info"/>`. Reply with supported Jingle/WebRTC features (`urn:xmpp:jingle:1`, `urn:xmpp:jingle:apps:rtp:1`, `urn:xmpp:jingle:apps:rtp:audio`, `urn:xmpp:jingle:apps:rtp:video`, `urn:xmpp:jingle:transports:ice-udp:1`, `urn:xmpp:jingle:apps:dtls:0`, `urn:ietf:rfc:5888`, `urn:ietf:rfc:5761`, `http://jitsi.org/tcc`, `http://jitsi.org/protocol/colibri`, `urn:xmpp:jingle:transports:dtls-sctp:1`).

5. **Keepalive:** While joined, `kerm-meet-rt` sends periodic XEP-0199 ping IQs (`<ping xmlns="urn:xmpp:ping"/>`, default every 25 s) to prevent Prosody / WebSocket reverse-proxy idle resets. A peer framing close ends the signaling session after the close reply. Local cancellation sends unavailable presence and a framing close even while room confirmation is pending. Once signaling disconnects, the client stops local media, discards late media events, and shows the local microphone and camera as off in the footer and participant list without changing mute preferences. [RFC 7395, section 3.6](https://www.rfc-editor.org/rfc/rfc7395.html#section-3.6)

---

## 3. Media Negotiation (Jingle → WebRTC / JVB)

- **Bridge allocation trigger:** Jicofo sends `<jingle action="session-initiate">` once **2 or more** participants are present in the MUC. `kerm-meet-rt` acknowledges every Jingle `iq type="set"` with `<iq type="result"/>`, translates the offer via `kerm-meet-media` (`str0m` Sans-IO), and replies with `<jingle action="session-accept">` carrying DTLS fingerprint, ICE `ufrag`/`pwd`, host and optional `turns` relay candidates.
- **Dynamic SSRC updates & multi-speaker mixing:** Jicofo sends `<jingle action="source-add">` / `source-remove` as peers join or leave; `kerm-meet-rt` parses `<ssrc-info owner=".../endpoint_id"/>` and `msid`, and `kerm-meet-media` runs `str0m` in RTP mode (`Event::RtpPacket`) to demux inbound packets by `header.ssrc` into per-SSRC `OpusDecoder` instances, attribute RFC 6464 / RMS VU levels to the right participant, and mix concurrent speakers' 20 ms PCM frames via `mix_mono_frames` before playback.
- **Verified codecs offered by JVB:**
  - **Audio:** `opus/48000` (`pt=111`, mono VoIP via pure-Rust `opus1`, in-band FEC enabled, RFC 6464 audio-level header extension enabled).
  - **Video:** `AV1/90000` (`pt=41`), `VP8/90000` (`pt=100`), `VP9/90000` (`pt=101`).
  - **Recommended v1 codecs for `kerm-meet`:** **Opus** (audio) + **VP8** (video — lowest CPU & simulcast-friendly).
- **Transport:** Single bundled ICE-UDP candidate on JVB port `443` (`dtls hash="sha-256" setup="actpass"`), optional RFC 8656 `turns` TCP:443 relay (`turn-client-rustls`) allocated from XEP-0215 `extdisco` (credentials redacted everywhere), plus SCTP DataChannel (`config.bridgeChannel.preferSctp = true`) for Colibri bridge messages (`DominantSpeakerEndpointChangeEvent`, `ReceiverVideoConstraints`).
- **Simulcast constraints & bidirectional VP8 video:** Server `config.js` advertises `disableSimulcast = false`, minimum video `320×180` at `15–30 fps`. In MUC presence, `kerm-meet-rt` advertises `<jitsi_participant_codecType>vp8</jitsi_participant_codecType>` and `<jitsi_participant_codecList>vp8</jitsi_participant_codecList>` so remote browsers switch from AV1/VP9 to VP8.
  - **Receive:** Over the Colibri bridge channel (SCTP `DataChannel` `"JVB data channel"` or fallback JVB `<web-socket url="wss://..."/>`), `kerm-meet-media` sends `ReceiverVideoConstraints` (`maxHeight: 180` for Halfblocks, `360` for HD Kitty/Sixel, `0` when paused, plus optional `onStageSources`/`constraints` keyed by `<ep>-v0`) and consumes `DominantSpeakerEndpointChangeEvent`. Inbound VP8 RTP packets are depacketized per RFC 7741, decoded per SSRC via pure-Rust `vp8-decoder` with rate-limited RTCP PLI keyframe requests on loss/error, converted BT.601 I420→RGBA8, and emitted best-effort (`<= 20 fps`, non-blocking) so audio ticks are never stalled.
  - **Send:** Local webcam frames captured via `nokhwa` (pure-Rust MJPEG/YUYV/NV12/RGB decoding, SIMD Hamming even-dimension downscale via `fast_image_resize` to `<= 960×540` at `<= 20 fps`) are emitted best-effort for local TUI preview and encoded off-thread via pure-Rust `vp8-encoder` (BT.601 RGBA8→I420, 1.2 Mbps target, immediate keyframe on `str0m` `Event::KeyframeRequest` RTCP PLI/FIR), packetized per RFC 7741 (`<= 1200` B/packet, 90 kHz clock), and transmitted over the negotiated `str0m` video RTP track synchronized with MUC `<videomuted>`. While alone in a room (before Jicofo sends `session-initiate`), `LocalCameraPreview` runs the same `CameraPipeline` off-thread for live local preview and deterministically releases the OS camera handle before the `WebRTC` session acquires it on peer arrival.

---

## 4. Known Scope Boundaries (v1)

- **In scope:** Open/ad-hoc rooms (SASL `ANONYMOUS`), authenticated kChat-bridged rooms (`KERM_MEET_JWT`), 10-digit meeting code resolution (CLI + lobby), optional `/2/profile` lobby auto-nick, participant presence & in-room chat, live bidirectional Opus audio (`str0m` + `cpal`), live VP8 video receive (Halfblocks + Kitty/Sixel) and webcam send (`nokhwa`).
- **Out of scope for v1:** Jitsi E2EE (SFrame / Olm Insertable Streams), local screen-sharing capture, acoustic echo cancellation (AEC — headphones recommended initially).
