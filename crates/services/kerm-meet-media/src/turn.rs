//! RFC 8656 `turns` (TLS over TCP:443) TURN relay client powered by `turn-client-rustls`.
//!
//! Credentials from XEP-0215 `extdisco` are never logged or included in error messages.

mod handshake;

use std::{
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};

use kerm_meet_rt::ExtDiscoService;
use rustls::ClientConfig;
use rustls_pki_types::ServerName;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};
use tracing::{debug, warn};
use turn_client_rustls::{
    TurnClientApi, TurnClientRustls, TurnConfig, TurnPollRet, TurnRecvRet,
    proto::{
        api::Transmit,
        types::{TransportType, TurnCredentials},
    },
};

use self::handshake::{build_tls_config, resolve_turn_addr};
use crate::error::MeetMediaError;

const TURN_CONNECT_TIMEOUT: Duration = Duration::from_secs(6);
const TURN_ALLOCATE_TIMEOUT: Duration = Duration::from_secs(6);
const TCP_READ_BUF_BYTES: usize = 8192;

/// Active `turns` TCP:443 relay allocation ready to exchange UDP packets with JVB peers.
pub struct TurnRelay {
    client: TurnClientRustls,
    stream: TcpStream,
    relayed_addr: SocketAddr,
    origin: Instant,
    read_buf: Vec<u8>,
    pending_write: Vec<u8>,
    pending_write_offset: usize,
}

impl std::fmt::Debug for TurnRelay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TurnRelay")
            .field("relayed_addr", &self.relayed_addr)
            .finish_non_exhaustive()
    }
}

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

    async fn connect_addr(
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

    /// Returns the allocated public UDP relay address assigned by Coturn.
    #[must_use]
    pub const fn relayed_addr(&self) -> SocketAddr {
        self.relayed_addr
    }

    /// Ensures a TURN permission exists for `peer` and relays `payload` to it.
    ///
    /// # Errors
    /// Returns [`MeetMediaError::Turn`] if writing to the TLS socket fails.
    pub async fn send_to_peer(
        &mut self,
        peer: SocketAddr,
        payload: &[u8],
    ) -> Result<(), MeetMediaError> {
        let now = self.turn_now();
        self.enqueue_client_transmits(now);
        if !self.client.have_permission(TransportType::Udp, peer.ip()) {
            if let Err(err) = self
                .client
                .create_permission(TransportType::Udp, peer.ip(), now)
            {
                warn!(%peer, error = %err, "TURN create_permission failed");
            }
            self.enqueue_client_transmits(now);
        }
        match self
            .client
            .send_to(TransportType::Udp, peer, payload.to_vec(), now)
        {
            Ok(Some(build)) => {
                let tx = build.build();
                self.pending_write.extend_from_slice(tx.data.as_ref());
            }
            Ok(None) => {}
            Err(err) => {
                // First packet to a new peer arrives while CreatePermission is still in flight;
                // log and still flush_transmits() so the queued CreatePermission is sent.
                tracing::debug!(%peer, error = %err, "TURN send_to deferred");
            }
        }
        self.flush_transmits().await
    }

    /// Polls the TURN TCP socket for inbound relayed peer packets.
    ///
    /// Strictly cancellation-safe for `tokio::select!`: the only `.await` is
    /// `TcpStream::read`. Call [`Self::flush_transmits`] outside the `select!`
    /// race to send any outbound TURN/TLS bytes queued by `client.recv`.
    ///
    /// # Errors
    /// Returns [`MeetMediaError::Turn`] if the TURN TLS stream closes or errors.
    pub async fn recv_peer_packet(
        &mut self,
    ) -> Result<Option<(SocketAddr, Vec<u8>)>, MeetMediaError> {
        if let Some(pkt) = self.client.poll_recv(self.turn_now()) {
            return Ok(Some((pkt.peer, pkt.data().to_vec())));
        }
        let n = self
            .stream
            .read(&mut self.read_buf)
            .await
            .map_err(|err| MeetMediaError::Turn(format!("TURN read failed: {err}")))?;
        if n == 0 {
            return Err(MeetMediaError::Turn("TURN connection closed".to_owned()));
        }
        let now = self.turn_now();
        let ret = self.client.recv(self.inbound_transmit(n), now);
        if let TurnRecvRet::PeerData(peer_data) = ret {
            return Ok(Some((peer_data.peer, peer_data.data().to_vec())));
        }
        Ok(self
            .client
            .poll_recv(now)
            .map(|p| (p.peer, p.data().to_vec())))
    }

    /// Flushes any queued outbound TURN/TLS bytes to the TCP socket.
    ///
    /// Tracks the write cursor across partial writes so TLS record framing is
    /// preserved even if a write future is cancelled under backpressure.
    ///
    /// # Errors
    /// Returns [`MeetMediaError::Turn`] if writing to the TLS socket fails.
    pub async fn flush_transmits(&mut self) -> Result<(), MeetMediaError> {
        loop {
            self.flush_pending_buf().await?;
            let Some(tx) = self.client.poll_transmit(self.turn_now()) else {
                return Ok(());
            };
            self.pending_write.extend_from_slice(&tx.data);
        }
    }

    /// Advances TURN timers and flushes any pending refresh/keepalive packets.
    ///
    /// Returns `false` if the TURN allocation has closed and should be cleared by the caller.
    pub async fn poll_timers(&mut self) -> bool {
        if matches!(self.client.poll(self.turn_now()), TurnPollRet::Closed) {
            warn!("TURN relay allocation closed");
            return false;
        }
        if let Err(err) = self.flush_transmits().await {
            warn!(error = %err, "TURN timer flush failed");
        }
        true
    }

    fn inbound_transmit(&self, n: usize) -> Transmit<Vec<u8>> {
        Transmit::new(
            self.read_buf[..n].to_vec(),
            TransportType::Tcp,
            self.client.remote_addr(),
            self.client.local_addr(),
        )
    }

    fn enqueue_client_transmits(&mut self, now: turn_client_rustls::proto::types::Instant) {
        while let Some(tx) = self.client.poll_transmit(now) {
            self.pending_write.extend_from_slice(&tx.data);
        }
    }

    async fn flush_pending_buf(&mut self) -> Result<(), MeetMediaError> {
        while self.pending_write_offset < self.pending_write.len() {
            let n = self
                .stream
                .write(&self.pending_write[self.pending_write_offset..])
                .await
                .map_err(|err| MeetMediaError::Turn(format!("TURN write failed: {err}")))?;
            if n == 0 {
                return Err(MeetMediaError::Turn(
                    "TURN connection closed during write".to_owned(),
                ));
            }
            self.pending_write_offset += n;
        }
        self.pending_write.clear();
        self.pending_write_offset = 0;
        Ok(())
    }

    fn turn_now(&self) -> turn_client_rustls::proto::types::Instant {
        let elapsed = self.origin.elapsed();
        let nanos = i64::try_from(elapsed.as_nanos()).unwrap_or(i64::MAX);
        turn_client_rustls::proto::types::Instant::from_nanos(nanos)
    }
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

#[cfg(test)]
mod tests;
