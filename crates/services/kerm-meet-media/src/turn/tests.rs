//! Loopback TLS tests for [`TurnRelay`].
#![expect(
    clippy::let_underscore_must_use,
    reason = "loopback TURN TLS test servers ignore expected peer disconnects during teardown"
)]

use std::{
    io::{Read, Write},
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use rustls::{
    ClientConfig, DigitallySignedStruct, ServerConfig, ServerConnection,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature},
};
use rustls_pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime, pem::PemObject};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{mpsc, watch},
    time::timeout,
};
use turn_client_rustls::{
    TurnClientApi,
    proto::types::{
        TransportType, TurnCredentials,
        attribute::{Data, Lifetime, XorPeerAddress, XorRelayedAddress},
        message::{ALLOCATE, CREATE_PERMISSION, DATA, SEND},
        stun::{
            attribute::{ErrorCode, Nonce, Realm},
            message::{
                IntegrityAlgorithm, LongTermKeyCredentials, Message, MessageWriteExt,
                MessageWriteVec,
            },
            prelude::MessageWrite,
        },
    },
};

use super::{MAX_PENDING_WRITE_BYTES, TurnIoEvent, TurnRecvResult, TurnRelay};

const TEST_CERT_PEM: &str = "\
-----BEGIN CERTIFICATE-----
MIIBHjCBxKADAgECAggWW+u4xiACBDAKBggqhkjOPQQDAjAUMRIwEAYDVQQDEwls
b2NhbGhvc3QwIBcNMjYxMjA3MTY0NDEwWhgPMjA3NjEyMDgxNjQ0MTBaMBQxEjAQ
BgNVBAMTCWxvY2FsaG9zdDBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABJ4IwF+J
2SgJ9tix7YGgxdyv6qrkY1dxkqieKq2yXWhUpPecYbicdJMUILO/+wUdQuoSgY/y
c9KLnH2jSHOx9MkwCgYIKoZIzj0EAwIDSQAwRgIhAPbnRgNcOiFwJ+pWmGayw4lj
+f5sDWxwSP0U6vR0MFPYAiEAmOG1z8YCCV7j0vFk6CQqQ/DzHDK2Kz4Hig58QMuQ
ZzU=
-----END CERTIFICATE-----";

const TEST_KEY_PEM: &str = "\
-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQg11/GaP6igQLjIHzt
LXmHhYNFZ7DvNuoInr9Epo45zG2hRANCAASeCMBfidkoCfbYse2BoMXcr+qq5GNX
cZKoniqtsl1oVKT3nGG4nHSTFCCzv/sFHULqEoGP8nPSi5x9o0hzsfTJ
-----END PRIVATE KEY-----";

const TEST_REALM: &str = "test.realm";
const TEST_NONCE: &str = "test-nonce-1";
const TEST_USER: &str = "turn-user";
const TEST_PASS: &str = "turn-pass";

#[derive(Debug)]
struct AcceptAnyCert(CryptoProvider);

impl ServerCertVerifier for AcceptAnyCert {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

fn test_client_config() -> Result<Arc<ClientConfig>, Box<dyn std::error::Error>> {
    let provider = kerm_core::default_crypto_provider();
    let verifier = Arc::new(AcceptAnyCert(provider.clone()));
    let cfg = ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    Ok(Arc::new(cfg))
}

fn test_server_config() -> Result<Arc<ServerConfig>, Box<dyn std::error::Error>> {
    let cert = CertificateDer::from_pem_slice(TEST_CERT_PEM.as_bytes())?;
    let key = PrivateKeyDer::from_pem_slice(TEST_KEY_PEM.as_bytes())?;
    let mut cfg =
        ServerConfig::builder_with_provider(Arc::new(kerm_core::default_crypto_provider()))
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)?;
    cfg.send_tls13_tickets = 0;
    Ok(Arc::new(cfg))
}

fn long_term_key() -> LongTermKeyCredentials {
    LongTermKeyCredentials::new(
        TEST_USER.to_owned(),
        TEST_PASS.to_owned(),
        TEST_REALM.to_owned(),
    )
}

struct MockServerState {
    relayed: SocketAddr,
    challenged: bool,
    stale_nonce_once: Option<(SocketAddr, Vec<u8>)>,
    perm_count: Arc<AtomicUsize>,
    read_gate: Option<watch::Receiver<bool>>,
}

fn build_data_indication(peer: SocketAddr, payload: &[u8]) -> Vec<u8> {
    let mut ind = Message::builder_indication(DATA, MessageWriteVec::new());
    let tx_id = ind.transaction_id();
    let _ = ind.add_attribute(&XorPeerAddress::new(peer, tx_id));
    let _ = ind.add_attribute(&Data::new(payload));
    ind.finish()
}

fn build_turn_reply(msg: &Message<'_>, state: &mut MockServerState) -> Option<Vec<u8>> {
    if msg.has_method(ALLOCATE) && !state.challenged {
        state.challenged = true;
        let mut reply = Message::builder_error(msg, MessageWriteVec::new());
        let _ = reply.add_attribute(&Realm::new(TEST_REALM).ok()?);
        let _ = reply.add_attribute(&Nonce::new(TEST_NONCE).ok()?);
        let _ = reply.add_attribute(&ErrorCode::builder(ErrorCode::UNAUTHORIZED).build().ok()?);
        return Some(reply.finish());
    }
    if msg.has_method(ALLOCATE) {
        let mut reply = Message::builder_success(msg, MessageWriteVec::new());
        let tx_id = reply.transaction_id();
        let _ = reply.add_attribute(&XorRelayedAddress::new(state.relayed, tx_id));
        let _ = reply.add_attribute(&Lifetime::new(600));
        let _ = reply.add_message_integrity(&long_term_key().into(), IntegrityAlgorithm::Sha1);
        return Some(reply.finish());
    }
    if msg.has_method(CREATE_PERMISSION) {
        let count = state.perm_count.fetch_add(1, Ordering::SeqCst) + 1;
        if count == 2
            && let Some((peer, payload)) = state.stale_nonce_once.take()
        {
            let mut reply = Message::builder_error(msg, MessageWriteVec::new());
            let _ = reply.add_attribute(&Realm::new(TEST_REALM).ok()?);
            let _ = reply.add_attribute(&Nonce::new("test-nonce-2").ok()?);
            let _ = reply.add_attribute(&ErrorCode::builder(ErrorCode::STALE_NONCE).build().ok()?);
            let mut bytes = reply.finish();
            bytes.extend_from_slice(&build_data_indication(peer, &payload));
            return Some(bytes);
        }
        let mut reply = Message::builder_success(msg, MessageWriteVec::new());
        let _ = reply.add_message_integrity(&long_term_key().into(), IntegrityAlgorithm::Sha1);
        return Some(reply.finish());
    }
    None
}

async fn flush_server_tls(
    tls: &mut ServerConnection,
    stream: &mut TcpStream,
) -> std::io::Result<()> {
    let mut out = Vec::new();
    while tls.wants_write() {
        out.clear();
        tls.write_tls(&mut out)?;
        if !out.is_empty() {
            stream.write_all(&out).await?;
        }
    }
    Ok(())
}

async fn run_mock_turn_server(
    listener: TcpListener,
    mut state: MockServerState,
    sent_tx: mpsc::Sender<(SocketAddr, Vec<u8>)>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let server_cfg = test_server_config().map_err(|e| e.to_string())?;
    let (mut stream, _) = listener.accept().await?;
    let mut tls = ServerConnection::new(server_cfg)?;
    let mut net_buf = vec![0_u8; 8192];
    let mut plain_buf = Vec::new();

    loop {
        if let Some(gate) = state.read_gate.as_mut() {
            while !*gate.borrow() {
                if gate.changed().await.is_err() {
                    return Ok(());
                }
            }
        }
        let n = stream.read(&mut net_buf).await?;
        if n == 0 {
            return Ok(());
        }
        let mut slice = &net_buf[..n];
        while !slice.is_empty() {
            let consumed = tls.read_tls(&mut slice)?;
            if consumed == 0 {
                break;
            }
            tls.process_new_packets()?;
            drain_plaintext(&mut tls, &mut plain_buf);
        }
        handle_stun_frames(&mut plain_buf, &mut tls, &mut state, &sent_tx).await;
        flush_server_tls(&mut tls, &mut stream).await?;
    }
}

fn drain_plaintext(tls: &mut ServerConnection, plain_buf: &mut Vec<u8>) {
    let mut chunk = [0_u8; 4096];
    while let Ok(read) = tls.reader().read(&mut chunk) {
        if read == 0 {
            break;
        }
        plain_buf.extend_from_slice(&chunk[..read]);
    }
}

async fn handle_stun_frames(
    plain_buf: &mut Vec<u8>,
    tls: &mut ServerConnection,
    state: &mut MockServerState,
    sent_tx: &mpsc::Sender<(SocketAddr, Vec<u8>)>,
) {
    while plain_buf.len() >= 20 {
        let body_len = usize::from(u16::from_be_bytes([plain_buf[2], plain_buf[3]]));
        let frame_len = 20 + body_len;
        if plain_buf.len() < frame_len {
            break;
        }
        let frame: Vec<u8> = plain_buf.drain(..frame_len).collect();
        let Ok(msg) = Message::from_bytes(&frame) else {
            continue;
        };
        if msg.has_method(SEND) {
            if let (Ok(peer), Ok(data)) = (
                msg.attribute::<XorPeerAddress>(),
                msg.attribute::<Data<'_>>(),
            ) {
                let _ = sent_tx
                    .send((peer.addr(msg.transaction_id()), data.data().to_vec()))
                    .await;
            }
        } else if let Some(reply) = build_turn_reply(&msg, state) {
            let _ = tls.writer().write_all(&reply);
        }
    }
}

#[tokio::test]
async fn send_to_peer_writes_encrypted_turn_send_indications_in_order()
-> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let server_addr = listener.local_addr()?;
    let expected_relayed: SocketAddr = "203.0.113.55:49152".parse()?;
    let target_peer: SocketAddr = "198.51.100.7:10000".parse()?;
    let (sent_tx, mut sent_rx) = mpsc::channel(4);

    let state = MockServerState {
        relayed: expected_relayed,
        challenged: false,
        stale_nonce_once: None,
        perm_count: Arc::new(AtomicUsize::new(0)),
        read_gate: None,
    };
    let server_task = tokio::spawn(run_mock_turn_server(listener, state, sent_tx));

    let server_name = ServerName::try_from("localhost".to_owned())?;
    let creds = TurnCredentials::new(TEST_USER, TEST_PASS);
    let mut relay =
        TurnRelay::connect_addr(server_addr, server_name, creds, test_client_config()?).await?;
    assert_eq!(relay.relayed_addr(), expected_relayed);

    // Wait past TURN MIN_STUN_REQUEST_CADENCE (50 ms) after allocation before CreatePermission.
    tokio::time::sleep(Duration::from_millis(60)).await;
    relay.send_to_peer(target_peer, b"bootstrap")?;
    while relay.has_pending_write() {
        relay.flush_ready().await?;
    }
    let _ = timeout(Duration::from_secs(2), poll_next_packet(&mut relay)).await??;

    // Subsequent calls must write encrypted TURN Send Indications over TLS without corrupting MAC.
    relay.send_to_peer(target_peer, b"first-srtp-packet")?;
    relay.send_to_peer(target_peer, b"second-srtp-packet")?;
    while relay.has_pending_write() {
        relay.flush_ready().await?;
    }

    let first = timeout(Duration::from_secs(2), sent_rx.recv())
        .await?
        .ok_or("TURN server never received first Send Indication")?;
    let second = timeout(Duration::from_secs(2), sent_rx.recv())
        .await?
        .ok_or("TURN server never received second Send Indication")?;

    assert_eq!(first, (target_peer, b"first-srtp-packet".to_vec()));
    assert_eq!(second, (target_peer, b"second-srtp-packet".to_vec()));

    drop(relay);
    let _ = timeout(Duration::from_secs(2), server_task).await;
    Ok(())
}

type MockServerHandle = (
    TurnRelay,
    mpsc::Receiver<(SocketAddr, Vec<u8>)>,
    Arc<AtomicUsize>,
    tokio::task::JoinHandle<Result<(), Box<dyn std::error::Error + Send + Sync>>>,
);

async fn spawn_mock_relay(
    relayed: SocketAddr,
    stale_nonce_once: Option<(SocketAddr, Vec<u8>)>,
) -> Result<MockServerHandle, Box<dyn std::error::Error + Send + Sync>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let server_addr = listener.local_addr()?;
    let perm_count = Arc::new(AtomicUsize::new(0));
    let (sent_tx, sent_rx) = mpsc::channel(4);
    let state = MockServerState {
        relayed,
        challenged: false,
        stale_nonce_once,
        perm_count: Arc::clone(&perm_count),
        read_gate: None,
    };
    let server_task = tokio::spawn(run_mock_turn_server(listener, state, sent_tx));
    let server_name = ServerName::try_from("localhost".to_owned())?;
    let creds = TurnCredentials::new(TEST_USER, TEST_PASS);
    let client_cfg = test_client_config().map_err(|e| e.to_string())?;
    let relay = TurnRelay::connect_addr(server_addr, server_name, creds, client_cfg).await?;
    Ok((relay, sent_rx, perm_count, server_task))
}

async fn poll_next_packet(relay: &mut TurnRelay) -> TurnRecvResult {
    loop {
        match relay.poll_io().await {
            TurnIoEvent::Packet(res) => return res,
            TurnIoEvent::WriteFlushed(res) => res?,
        }
    }
}

async fn recv_until_peer_data(
    relay: &mut TurnRelay,
) -> Result<Option<(SocketAddr, Vec<u8>)>, Box<dyn std::error::Error + Send + Sync>> {
    for _ in 0..4 {
        if let Some(pkt) = timeout(Duration::from_millis(500), poll_next_packet(relay)).await?? {
            return Ok(Some(pkt));
        }
    }
    Ok(None)
}

#[tokio::test]
async fn poll_io_is_cancel_safe_and_defers_outbound_flush()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let expected_relayed: SocketAddr = "203.0.113.55:49152".parse()?;
    let target_peer: SocketAddr = "198.51.100.7:10000".parse()?;
    let second_peer: SocketAddr = "198.51.100.8:10001".parse()?;
    let (mut relay, mut sent_rx, perm_count, server_task) = spawn_mock_relay(
        expected_relayed,
        Some((target_peer, b"inbound-peer-packet".to_vec())),
    )
    .await?;

    // Establish permission for target_peer first so Data Indications from it are accepted.
    tokio::time::sleep(Duration::from_millis(60)).await;
    relay.send_to_peer(target_peer, b"bootstrap-1")?;
    let _ = timeout(Duration::from_secs(2), poll_next_packet(&mut relay)).await??;
    assert_eq!(perm_count.load(Ordering::SeqCst), 1);

    // Cancel poll_io repeatedly inside tokio::select! while idle.
    for _ in 0..3 {
        let cancelled = tokio::select! {
            _ = relay.poll_io() => false,
            () = tokio::time::sleep(Duration::from_millis(5)) => true,
        };
        assert!(cancelled, "idle poll_io should be cancelled");
    }

    // Trigger second CreatePermission; server responds with 438 Stale Nonce + Data Indication.
    tokio::time::sleep(Duration::from_millis(60)).await;
    relay.send_to_peer(second_peer, b"bootstrap-2")?;
    assert_eq!(
        recv_until_peer_data(&mut relay).await?,
        Some((target_peer, b"inbound-peer-packet".to_vec()))
    );

    // Wait past STUN cadence; no retried CreatePermission should have been written yet.
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(perm_count.load(Ordering::SeqCst), 2);

    // Flushing outside select! sends the retried CreatePermission cleanly without TLS corruption.
    relay.try_flush_transmits()?;
    while relay.has_pending_write() {
        relay.flush_ready().await?;
    }
    let _ = timeout(Duration::from_secs(2), poll_next_packet(&mut relay)).await??;
    assert_eq!(perm_count.load(Ordering::SeqCst), 3);

    relay.send_to_peer(second_peer, b"after-retry")?;
    let delivered = timeout(Duration::from_secs(2), sent_rx.recv())
        .await?
        .ok_or("TURN server never received post-retry Send Indication")?;
    assert_eq!(delivered, (second_peer, b"after-retry".to_vec()));

    drop(relay);
    let _ = timeout(Duration::from_secs(2), server_task).await;
    Ok(())
}

#[tokio::test]
async fn flush_transmits_resumes_from_cursor_without_corrupting_tls()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let expected_relayed: SocketAddr = "203.0.113.55:49152".parse()?;
    let target_peer: SocketAddr = "198.51.100.7:10000".parse()?;
    let (mut relay, mut sent_rx, _, server_task) = spawn_mock_relay(expected_relayed, None).await?;

    tokio::time::sleep(Duration::from_millis(60)).await;
    relay.send_to_peer(target_peer, b"bootstrap")?;
    let _ = timeout(Duration::from_secs(2), poll_next_packet(&mut relay)).await??;

    // Enqueue two encrypted Send Indication TLS records into pending_write.
    let now = relay.turn_now();
    for payload in [b"partial-first".as_slice(), b"partial-second".as_slice()] {
        if let Ok(Some(build)) =
            relay
                .client
                .send_to(TransportType::Udp, target_peer, payload.to_vec(), now)
        {
            relay
                .pending_write
                .extend_from_slice(build.build().data.as_ref());
        }
    }

    // Simulate a mid-TLS-record partial write (17 bytes written before cancellation).
    assert!(relay.pending_write.len() > 17);
    relay.stream.write_all(&relay.pending_write[..17]).await?;
    relay.pending_write_offset = 17;

    // Resuming try_flush_transmits must finish the partial TLS record and the second record intact.
    relay.try_flush_transmits()?;
    while relay.has_pending_write() {
        relay.flush_ready().await?;
    }

    let first = timeout(Duration::from_secs(2), sent_rx.recv())
        .await?
        .ok_or("TURN server never received first resumed Send Indication")?;
    let second = timeout(Duration::from_secs(2), sent_rx.recv())
        .await?
        .ok_or("TURN server never received second resumed Send Indication")?;
    assert_eq!(first, (target_peer, b"partial-first".to_vec()));
    assert_eq!(second, (target_peer, b"partial-second".to_vec()));

    drop(relay);
    let _ = timeout(Duration::from_secs(2), server_task).await;
    Ok(())
}

type GatedMockHandle = (
    TurnRelay,
    mpsc::Receiver<(SocketAddr, Vec<u8>)>,
    watch::Sender<bool>,
    tokio::task::JoinHandle<Result<(), Box<dyn std::error::Error + Send + Sync>>>,
);

async fn spawn_gated_mock_relay(
    target_peer: SocketAddr,
) -> Result<GatedMockHandle, Box<dyn std::error::Error + Send + Sync>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let server_addr = listener.local_addr()?;
    let expected_relayed: SocketAddr = "203.0.113.55:49152".parse()?;
    let (sent_tx, sent_rx) = mpsc::channel(8192);
    let (gate_tx, gate_rx) = watch::channel(true);

    let state = MockServerState {
        relayed: expected_relayed,
        challenged: false,
        stale_nonce_once: None,
        perm_count: Arc::new(AtomicUsize::new(0)),
        read_gate: Some(gate_rx),
    };
    let server_task = tokio::spawn(run_mock_turn_server(listener, state, sent_tx));

    let server_name = ServerName::try_from("localhost".to_owned())?;
    let creds = TurnCredentials::new(TEST_USER, TEST_PASS);
    let client_cfg = test_client_config().map_err(|e| e.to_string())?;
    let mut relay = TurnRelay::connect_addr(server_addr, server_name, creds, client_cfg).await?;

    // Establish TURN permission while the mock server is actively reading, then pause reads.
    tokio::time::sleep(Duration::from_millis(60)).await;
    relay.send_to_peer(target_peer, b"bootstrap")?;
    let _ = timeout(Duration::from_secs(2), poll_next_packet(&mut relay)).await??;
    gate_tx.send(false)?;
    tokio::time::sleep(Duration::from_millis(20)).await;

    Ok((relay, sent_rx, gate_tx, server_task))
}

async fn drain_all_pending(
    relay: &mut TurnRelay,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    timeout(Duration::from_secs(3), async {
        while relay.has_pending_write() {
            relay.flush_ready().await?;
        }
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    })
    .await?
}

async fn expect_sentinel_after_filler(
    sent_rx: &mut mpsc::Receiver<(SocketAddr, Vec<u8>)>,
    target_peer: SocketAddr,
    filler: &[u8],
    sentinel: &[u8],
    forbidden: Option<&[u8]>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut saw_sentinel = false;
    timeout(Duration::from_secs(3), async {
        while let Some((peer, data)) = sent_rx.recv().await {
            assert_eq!(peer, target_peer);
            if let Some(dropped) = forbidden {
                assert_ne!(data, dropped, "dropped packet must never be sent");
            }
            if data == sentinel {
                saw_sentinel = true;
                break;
            }
            assert_eq!(data, filler);
        }
    })
    .await?;
    assert!(saw_sentinel, "post-recovery sentinel must arrive intact");
    Ok(())
}

async fn induce_backpressure(
    relay: &mut TurnRelay,
    target_peer: SocketAddr,
    payload: &[u8],
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    timeout(Duration::from_millis(150), async {
        for _ in 0..8192 {
            relay.send_to_peer(target_peer, payload)?;
            if relay.has_pending_write() {
                break;
            }
        }
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    })
    .await??;
    assert!(relay.has_pending_write());
    Ok(())
}

#[tokio::test]
async fn backpressure_does_not_stall_media_command_loop_and_recovers_cleanly()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let target_peer: SocketAddr = "198.51.100.7:10000".parse()?;
    let (mut relay, mut sent_rx, gate_tx, server_task) =
        spawn_gated_mock_relay(target_peer).await?;
    let (cmd_tx, mut cmd_rx) = mpsc::channel::<&'static str>(4);
    let payload = vec![0xAB_u8; 1200];

    induce_backpressure(&mut relay, target_peer, &payload).await?;

    let cmd_sender = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(25)).await;
        let _ = cmd_tx.send("mute").await;
    });

    let (cmd_handled, ticks_seen) = timeout(Duration::from_millis(150), async {
        let mut tick = tokio::time::interval(Duration::from_millis(10));
        let (mut cmd_handled, mut ticks_seen) = (false, 0_usize);
        while !(cmd_handled && ticks_seen >= 2) {
            relay.send_to_peer(target_peer, &payload)?;
            tokio::select! {
                biased;
                Some(cmd) = cmd_rx.recv() => { assert_eq!(cmd, "mute"); cmd_handled = true; }
                TurnIoEvent::WriteFlushed(res) = relay.poll_io() => res?,
                _ = tick.tick() => { ticks_seen += 1; assert!(relay.poll_timers()); }
            }
        }
        Ok::<(bool, usize), Box<dyn std::error::Error + Send + Sync>>((cmd_handled, ticks_seen))
    })
    .await??;

    cmd_sender.abort();
    assert!(cmd_handled && ticks_seen >= 2);
    assert!(relay.pending_write_len() <= MAX_PENDING_WRITE_BYTES + 4096);

    gate_tx.send(true)?;
    drain_all_pending(&mut relay).await?;
    relay.send_to_peer(target_peer, b"after-backpressure")?;
    drain_all_pending(&mut relay).await?;
    expect_sentinel_after_filler(
        &mut sent_rx,
        target_peer,
        &payload,
        b"after-backpressure",
        None,
    )
    .await?;

    drop(relay);
    let _ = timeout(Duration::from_secs(2), server_task).await;
    Ok(())
}

#[tokio::test]
async fn pending_write_cap_drops_new_media_without_corrupting_queued_tls()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let target_peer: SocketAddr = "198.51.100.7:10000".parse()?;
    let (mut relay, mut sent_rx, gate_tx, server_task) =
        spawn_gated_mock_relay(target_peer).await?;

    let filler = vec![0xCD_u8; 1200];
    for _ in 0..8192 {
        relay.send_to_peer(target_peer, &filler)?;
        if relay.pending_write_len() >= MAX_PENDING_WRITE_BYTES {
            break;
        }
    }
    let queued_at_cap = relay.pending_write_len();
    assert!(queued_at_cap >= MAX_PENDING_WRITE_BYTES);

    // Packets sent while at cap must be dropped before TLS framing.
    relay.send_to_peer(target_peer, b"must-be-dropped")?;
    assert_eq!(relay.pending_write_len(), queued_at_cap);

    gate_tx.send(true)?;
    drain_all_pending(&mut relay).await?;
    relay.send_to_peer(target_peer, b"post-cap-recovery")?;
    drain_all_pending(&mut relay).await?;
    expect_sentinel_after_filler(
        &mut sent_rx,
        target_peer,
        &filler,
        b"post-cap-recovery",
        Some(b"must-be-dropped"),
    )
    .await?;

    drop(relay);
    let _ = timeout(Duration::from_secs(2), server_task).await;
    Ok(())
}
