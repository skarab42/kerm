//! RFC 8656 `turns` (TLS over TCP:443) TURN relay client powered by `turn-client-rustls`.
//!
//! Credentials from XEP-0215 `extdisco` are never logged or included in error messages.

mod handshake;

use std::{
    io,
    net::SocketAddr,
    time::{Duration, Instant},
};

use tokio::{io::Interest, net::TcpStream};
use tracing::{debug, warn};
use turn_client_rustls::{
    TurnClientApi, TurnClientRustls, TurnPollRet, TurnRecvRet,
    proto::{api::Transmit, types::TransportType},
};

pub use self::handshake::select_turns_service;
use crate::error::MeetMediaError;

const TURN_CONNECT_TIMEOUT: Duration = Duration::from_secs(6);
const TURN_ALLOCATE_TIMEOUT: Duration = Duration::from_secs(6);
const TCP_READ_BUF_BYTES: usize = 8192;
const MAX_PENDING_WRITE_BYTES: usize = 256 * 1024;

/// Inbound relayed peer UDP datagram `(peer_addr, payload)`.
pub type TurnPeerPacket = (SocketAddr, Vec<u8>);

/// Result of receiving a relayed peer packet from a TURN allocation.
pub type TurnRecvResult = Result<Option<TurnPeerPacket>, MeetMediaError>;

/// Outcome of polling the TURN TCP socket for inbound packets or outbound write readiness.
#[derive(Debug)]
pub enum TurnIoEvent {
    /// An inbound relayed peer packet (or `None` for control-only TURN frames).
    Packet(TurnRecvResult),
    /// Outbound buffered TURN/TLS bytes were flushed (or the write failed).
    WriteFlushed(Result<(), MeetMediaError>),
}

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
    /// Returns the allocated public UDP relay address assigned by Coturn.
    #[must_use]
    pub const fn relayed_addr(&self) -> SocketAddr {
        self.relayed_addr
    }

    /// Returns `true` when already-framed TURN/TLS bytes are queued for socket write.
    #[must_use]
    pub const fn has_pending_write(&self) -> bool {
        self.pending_write_offset < self.pending_write.len()
    }

    const fn pending_write_len(&self) -> usize {
        self.pending_write
            .len()
            .saturating_sub(self.pending_write_offset)
    }

    /// Ensures a TURN permission exists for `peer` and queues `payload` for non-blocking send.
    ///
    /// Drops the new media packet before TLS framing when queued outbound bytes already reach
    /// [`MAX_PENDING_WRITE_BYTES`], preserving framing of already-buffered records.
    ///
    /// # Errors
    /// Returns [`MeetMediaError::Turn`] if writing to the TLS socket fails fatally.
    pub fn send_to_peer(&mut self, peer: SocketAddr, payload: &[u8]) -> Result<(), MeetMediaError> {
        let now = self.turn_now();
        self.enqueue_client_transmits(now);
        self.ensure_permission(peer, now);
        if !self.try_reserve_media_capacity(peer)? {
            return Ok(());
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
                // log and still try_flush_transmits() so the queued CreatePermission is sent.
                debug!(%peer, error = %err, "TURN send_to deferred");
            }
        }
        self.try_flush_transmits()
    }

    /// Waits for either inbound TURN data or outbound TCP writability when bytes are queued.
    ///
    /// Strictly cancellation-safe for `tokio::select!`: the only `.await` is `TcpStream::ready`.
    pub async fn poll_io(&mut self) -> TurnIoEvent {
        if let Some(pkt) = self.client.poll_recv(self.turn_now()) {
            return TurnIoEvent::Packet(Ok(Some((pkt.peer, pkt.data().to_vec()))));
        }
        loop {
            let interest = if self.has_pending_write() {
                Interest::READABLE | Interest::WRITABLE
            } else {
                Interest::READABLE
            };
            let ready = match self.stream.ready(interest).await {
                Ok(ready) => ready,
                Err(err) => {
                    return TurnIoEvent::Packet(Err(MeetMediaError::Turn(format!(
                        "TURN readiness wait failed: {err}"
                    ))));
                }
            };
            if ready.is_writable() && self.has_pending_write() {
                match self.try_flush_transmits_count() {
                    Ok(0) => {}
                    Ok(_) => return TurnIoEvent::WriteFlushed(Ok(())),
                    Err(err) => return TurnIoEvent::WriteFlushed(Err(err)),
                }
            }
            if ready.is_readable()
                && let Some(res) = self.try_recv_peer_packet()
            {
                return TurnIoEvent::Packet(res);
            }
        }
    }

    /// Non-blocking flush of queued outbound TURN/TLS bytes to the TCP socket.
    ///
    /// Returns `Ok(())` immediately on `WouldBlock` while preserving the exact write cursor
    /// across partial writes so TLS record framing stays intact.
    ///
    /// # Errors
    /// Returns [`MeetMediaError::Turn`] if the TCP socket closes or fails.
    pub fn try_flush_transmits(&mut self) -> Result<(), MeetMediaError> {
        let _ = self.try_flush_transmits_count()?;
        Ok(())
    }

    /// Waits until the TURN TCP socket is writable and flushes queued outbound bytes.
    ///
    /// Strictly cancellation-safe for `tokio::select!`: the only `.await` is `TcpStream::writable`.
    ///
    /// # Errors
    /// Returns [`MeetMediaError::Turn`] if the TCP socket closes or fails.
    pub async fn flush_ready(&mut self) -> Result<(), MeetMediaError> {
        self.stream
            .writable()
            .await
            .map_err(|err| MeetMediaError::Turn(format!("TURN writable wait failed: {err}")))?;
        self.try_flush_transmits()
    }

    /// Advances TURN timers and attempts a non-blocking flush of refresh/keepalive packets.
    ///
    /// Returns `false` if the TURN allocation has closed or the socket failed fatally.
    pub fn poll_timers(&mut self) -> bool {
        if matches!(self.client.poll(self.turn_now()), TurnPollRet::Closed) {
            warn!("TURN relay allocation closed");
            return false;
        }
        if let Err(err) = self.try_flush_transmits() {
            warn!(error = %err, "TURN timer flush failed");
            return false;
        }
        true
    }

    fn ensure_permission(
        &mut self,
        peer: SocketAddr,
        now: turn_client_rustls::proto::types::Instant,
    ) {
        if !self.client.have_permission(TransportType::Udp, peer.ip()) {
            if let Err(err) = self
                .client
                .create_permission(TransportType::Udp, peer.ip(), now)
            {
                warn!(%peer, error = %err, "TURN create_permission failed");
            }
            self.enqueue_client_transmits(now);
        }
    }

    fn try_reserve_media_capacity(&mut self, peer: SocketAddr) -> Result<bool, MeetMediaError> {
        if self.pending_write_len() < MAX_PENDING_WRITE_BYTES {
            return Ok(true);
        }
        self.try_flush_transmits()?;
        if self.pending_write_len() >= MAX_PENDING_WRITE_BYTES {
            debug!(
                %peer,
                pending_bytes = self.pending_write_len(),
                "dropping outbound TURN media packet under TCP backpressure"
            );
            return Ok(false);
        }
        Ok(true)
    }

    fn inbound_transmit(&self, n: usize) -> Transmit<Vec<u8>> {
        Transmit::new(
            self.read_buf[..n].to_vec(),
            TransportType::Tcp,
            self.client.remote_addr(),
            self.client.local_addr(),
        )
    }

    fn process_inbound_bytes(&mut self, n: usize) -> Option<TurnPeerPacket> {
        let now = self.turn_now();
        let ret = self.client.recv(self.inbound_transmit(n), now);
        if let TurnRecvRet::PeerData(peer_data) = ret {
            return Some((peer_data.peer, peer_data.data().to_vec()));
        }
        self.client
            .poll_recv(now)
            .map(|p| (p.peer, p.data().to_vec()))
    }

    fn try_recv_peer_packet(&mut self) -> Option<TurnRecvResult> {
        match self.stream.try_read(&mut self.read_buf) {
            Ok(0) => Some(Err(MeetMediaError::Turn(
                "TURN connection closed".to_owned(),
            ))),
            Ok(n) => Some(Ok(self.process_inbound_bytes(n))),
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => None,
            Err(err) => Some(Err(MeetMediaError::Turn(format!(
                "TURN read failed: {err}"
            )))),
        }
    }

    fn enqueue_client_transmits(&mut self, now: turn_client_rustls::proto::types::Instant) {
        while let Some(tx) = self.client.poll_transmit(now) {
            self.pending_write.extend_from_slice(&tx.data);
        }
    }

    fn try_flush_transmits_count(&mut self) -> Result<usize, MeetMediaError> {
        let mut total_written = 0;
        loop {
            self.enqueue_client_transmits(self.turn_now());
            if !self.has_pending_write() {
                return Ok(total_written);
            }
            let (written, blocked) = self.try_write_pending()?;
            total_written += written;
            if blocked {
                return Ok(total_written);
            }
        }
    }

    fn try_write_pending(&mut self) -> Result<(usize, bool), MeetMediaError> {
        let mut written = 0;
        while self.pending_write_offset < self.pending_write.len() {
            match self
                .stream
                .try_write(&self.pending_write[self.pending_write_offset..])
            {
                Ok(0) => {
                    return Err(MeetMediaError::Turn(
                        "TURN connection closed during write".to_owned(),
                    ));
                }
                Ok(n) => {
                    self.pending_write_offset += n;
                    written += n;
                }
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                    if self.pending_write_offset > 0 {
                        self.pending_write.drain(..self.pending_write_offset);
                        self.pending_write_offset = 0;
                    }
                    return Ok((written, true));
                }
                Err(err) => {
                    return Err(MeetMediaError::Turn(format!("TURN write failed: {err}")));
                }
            }
        }
        self.pending_write.clear();
        self.pending_write_offset = 0;
        Ok((written, false))
    }

    fn turn_now(&self) -> turn_client_rustls::proto::types::Instant {
        let elapsed = self.origin.elapsed();
        let nanos = i64::try_from(elapsed.as_nanos()).unwrap_or(i64::MAX);
        turn_client_rustls::proto::types::Instant::from_nanos(nanos)
    }
}

#[cfg(test)]
mod tests;
