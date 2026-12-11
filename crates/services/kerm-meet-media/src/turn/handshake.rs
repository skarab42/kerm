//! TURN allocation handshake, DNS resolution, and TLS client configuration.

use std::{net::SocketAddr, sync::Arc, time::Duration};

use rustls::{ClientConfig, RootCertStore};
use tokio::{io::AsyncReadExt, net::lookup_host, time::timeout};
use turn_client_rustls::{TurnClientApi, TurnEvent, TurnPollRet};

use super::{TURN_ALLOCATE_TIMEOUT, TurnRelay};
use crate::error::MeetMediaError;

impl TurnRelay {
    pub(super) async fn complete_allocation(&mut self) -> Result<(), MeetMediaError> {
        timeout(TURN_ALLOCATE_TIMEOUT, self.allocate_loop())
            .await
            .map_err(|_| MeetMediaError::Turn("TURN allocation timed out".to_owned()))?
    }

    async fn allocate_loop(&mut self) -> Result<(), MeetMediaError> {
        loop {
            let poll_ret = self.client.poll(self.turn_now());
            self.flush_transmits().await?;
            if let Some(done) = self.poll_allocation_event() {
                return done;
            }
            let wait = self.allocation_wait(&poll_ret)?;
            self.read_allocation_step(wait).await?;
        }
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

pub(super) async fn resolve_turn_addr(host: &str, port: u16) -> Result<SocketAddr, MeetMediaError> {
    let mut addrs = lookup_host((host, port))
        .await
        .map_err(|err| MeetMediaError::Turn(format!("DNS lookup failed: {err}")))?;
    addrs
        .next()
        .ok_or_else(|| MeetMediaError::Turn("TURN DNS returned no addresses".to_owned()))
}

pub(super) fn build_tls_config() -> Result<ClientConfig, MeetMediaError> {
    let roots = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let provider = kerm_meet_rt::default_crypto_provider();
    Ok(ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .map_err(|err| MeetMediaError::Turn(format!("TLS config failed: {err}")))?
        .with_root_certificates(roots)
        .with_no_client_auth())
}
