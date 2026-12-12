//! TURN allocation handshake, DNS resolution, and TLS client configuration.

use std::{
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};

use kerm_meet_rt::ExtDiscoService;
use rustls::{ClientConfig, RootCertStore};
use rustls_pki_types::ServerName;
use tokio::{
    io::AsyncReadExt,
    net::{TcpStream, lookup_host},
    time::timeout,
};
use tracing::debug;
use turn_client_rustls::{
    TurnClientApi, TurnClientRustls, TurnConfig, TurnEvent, TurnPollRet,
    proto::types::TurnCredentials,
};

use super::{TCP_READ_BUF_BYTES, TURN_ALLOCATE_TIMEOUT, TURN_CONNECT_TIMEOUT, TurnRelay};
use crate::error::MeetMediaError;

impl TurnRelay {
    /// Connects to the first usable `turns` TCP service from XEP-0215 `extdisco` and allocates a relay.
    ///
    /// Returns `Ok(None)` when no `turns` service with credentials is advertised.
    ///
    /// # Errors
    /// Returns [`MeetMediaError::Turn`] if TLS connection or TURN allocation fails.
    pub async fn connect_from_extdisco(
        services: &[ExtDiscoService],
    ) -> Result<Option<Self>, MeetMediaError> {
        let Some(svc) = select_turns_service(services) else {
            return Ok(None);
        };
        let (Some(username), Some(password)) = (svc.username.as_deref(), svc.password.as_deref())
        else {
            return Ok(None);
        };

        let remote_addr = resolve_turn_addr(&svc.host, svc.port).await?;
        let server_name = ServerName::try_from(svc.host.clone())
            .map_err(|_| MeetMediaError::Turn("invalid TURN TLS server name".to_owned()))?;
        let tls_config = build_tls_config()?;
        let creds = TurnCredentials::new(username, password);
        let relay =
            Self::connect_addr(remote_addr, server_name, creds, Arc::new(tls_config)).await?;
        debug!(host = %svc.host, port = svc.port, relayed = %relay.relayed_addr, "TURN relay allocated");
        Ok(Some(relay))
    }

    pub(super) async fn connect_addr(
        remote_addr: SocketAddr,
        server_name: ServerName<'static>,
        creds: TurnCredentials,
        tls_config: Arc<ClientConfig>,
    ) -> Result<Self, MeetMediaError> {
        let stream = timeout(TURN_CONNECT_TIMEOUT, TcpStream::connect(remote_addr))
            .await
            .map_err(|_| MeetMediaError::Turn("TURN TCP connect timed out".to_owned()))?
            .map_err(|err| MeetMediaError::Turn(format!("TURN TCP connect failed: {err}")))?;
        let local_addr = stream
            .local_addr()
            .map_err(|err| MeetMediaError::Turn(format!("local_addr failed: {err}")))?;
        let config = TurnConfig::new(creds);
        let client =
            TurnClientRustls::allocate(local_addr, remote_addr, config, server_name, tls_config);

        let mut relay = Self {
            client,
            stream,
            relayed_addr: SocketAddr::from(([0, 0, 0, 0], 0)),
            origin: Instant::now(),
            read_buf: vec![0_u8; TCP_READ_BUF_BYTES],
            pending_write: Vec::new(),
            pending_write_offset: 0,
        };
        relay.complete_allocation().await?;
        Ok(relay)
    }

    async fn complete_allocation(&mut self) -> Result<(), MeetMediaError> {
        timeout(TURN_ALLOCATE_TIMEOUT, self.allocate_loop())
            .await
            .map_err(|_| MeetMediaError::Turn("TURN allocation timed out".to_owned()))?
    }

    async fn allocate_loop(&mut self) -> Result<(), MeetMediaError> {
        loop {
            let poll_ret = self.client.poll(self.turn_now());
            self.flush_all().await?;
            if let Some(done) = self.poll_allocation_event() {
                return done;
            }
            let wait = self.allocation_wait(&poll_ret)?;
            self.read_allocation_step(wait).await?;
        }
    }

    async fn flush_all(&mut self) -> Result<(), MeetMediaError> {
        self.try_flush_transmits()?;
        while self.has_pending_write() {
            self.flush_ready().await?;
        }
        Ok(())
    }

    fn poll_allocation_event(&mut self) -> Option<Result<(), MeetMediaError>> {
        while let Some(ev) = self.client.poll_event() {
            match ev {
                TurnEvent::AllocationCreated(_, addr) => {
                    self.relayed_addr = addr;
                    return Some(Ok(()));
                }
                TurnEvent::AllocationCreateFailed(_) => {
                    return Some(Err(MeetMediaError::Turn(
                        "TURN server rejected allocation".to_owned(),
                    )));
                }
                _ => {}
            }
        }
        None
    }

    fn allocation_wait(&self, poll_ret: &TurnPollRet) -> Result<Duration, MeetMediaError> {
        match poll_ret {
            TurnPollRet::WaitUntil(at) => Ok(at
                .saturating_duration_since(self.turn_now())
                .max(Duration::from_millis(1))),
            TurnPollRet::Closed => Err(MeetMediaError::Turn(
                "TURN client closed during allocation".to_owned(),
            )),
            _ => Ok(Duration::from_millis(50)),
        }
    }

    async fn read_allocation_step(&mut self, wait: Duration) -> Result<(), MeetMediaError> {
        let Ok(read_res) = timeout(wait, self.stream.read(&mut self.read_buf)).await else {
            return Ok(());
        };
        let n = read_res
            .map_err(|err| MeetMediaError::Turn(format!("TURN handshake read failed: {err}")))?;
        if n == 0 {
            return Err(MeetMediaError::Turn(
                "TURN server closed during allocation".to_owned(),
            ));
        }
        let transmit = self.inbound_transmit(n);
        let _ = self.client.recv(transmit, self.turn_now());
        Ok(())
    }
}

async fn resolve_turn_addr(host: &str, port: u16) -> Result<SocketAddr, MeetMediaError> {
    let mut addrs = lookup_host((host, port))
        .await
        .map_err(|err| MeetMediaError::Turn(format!("DNS lookup failed: {err}")))?;
    addrs
        .next()
        .ok_or_else(|| MeetMediaError::Turn("TURN DNS returned no addresses".to_owned()))
}

fn build_tls_config() -> Result<ClientConfig, MeetMediaError> {
    let roots = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let provider = kerm_core::default_crypto_provider();
    Ok(ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .map_err(|err| MeetMediaError::Turn(format!("TLS config failed: {err}")))?
        .with_root_certificates(roots)
        .with_no_client_auth())
}

/// Selects the preferred `turns` TCP service from XEP-0215 `extdisco` results.
#[must_use]
pub fn select_turns_service(services: &[ExtDiscoService]) -> Option<&ExtDiscoService> {
    let is_turns = |s: &&ExtDiscoService| {
        s.service_type.eq_ignore_ascii_case("turns") && s.username.is_some() && s.password.is_some()
    };
    services
        .iter()
        .find(|s| is_turns(s) && s.transport.eq_ignore_ascii_case("tcp"))
        .or_else(|| services.iter().find(is_turns))
}
