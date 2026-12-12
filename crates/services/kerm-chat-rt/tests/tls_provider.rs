//! Verifies `kerm_chat_rt::run_session` installs a `rustls` `CryptoProvider` before `wss://` connect.

use std::time::Duration;

use kerm_chat_api::{BearerToken, ChatClient, HostResolver};
use kerm_chat_rt::{PusherConfig, RealtimeEvent, run_session};
use tokio::{net::TcpListener, sync::mpsc, time::timeout};
use url::Url;

#[tokio::test]
async fn wss_connect_without_preinstalled_provider_does_not_panic()
-> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;

    let server_task = tokio::spawn(async move {
        if let Ok((stream, _)) = listener.accept().await {
            drop(stream);
        }
    });

    let dummy_url = Url::parse("http://127.0.0.1:1")?;
    let token = BearerToken::parse("ik_tls_provider_test_token")?;
    let api = ChatClient::with_resolver(
        &token,
        HostResolver::with_overrides(dummy_url.clone(), dummy_url),
    )?;

    let mut cfg = PusherConfig::new(Vec::new());
    cfg.ws_url_override = Some(Url::parse(&format!("wss://{addr}"))?);
    cfg.handshake_timeout = Duration::from_secs(2);

    let (tx, mut rx) = mpsc::channel(16);
    let (_cmd_tx, mut cmd_rx) = mpsc::channel(4);

    let client_task = tokio::spawn(async move {
        run_session(&api, &cfg, &tx, &mut cmd_rx).await;
    });

    let saw_warning = timeout(Duration::from_secs(5), async {
        while let Some(ev) = rx.recv().await {
            if matches!(ev, RealtimeEvent::Warning(_)) {
                return true;
            }
        }
        false
    })
    .await?;

    drop(rx);
    client_task.await?;
    server_task.await?;

    assert!(
        saw_warning,
        "expected a clean TLS/IO Warning event rather than a panic or silent exit"
    );
    Ok(())
}
