//! UDP socket binding and TURN relay packet I/O helpers for the voice session loop.

use std::{net::SocketAddr, time::Instant};

use tokio::{net::UdpSocket, sync::mpsc};
use tracing::warn;

use crate::{
    colibri_ws::ColibriWsHandle,
    error::MeetMediaError,
    turn::{TurnIoEvent, TurnRelay},
    types::{VoiceEvent, VoiceSessionConfig},
    webrtc::VoicePeer,
};

pub(super) fn spawn_colibri_ws(
    config: &VoiceSessionConfig,
    event_tx: &mpsc::Sender<VoiceEvent>,
) -> Option<ColibriWsHandle> {
    config.offer.colibri_ws_url().and_then(|url| {
        ColibriWsHandle::spawn(
            url.to_owned(),
            config.initial_video_constraints.clone(),
            event_tx.clone(),
        )
    })
}

pub(super) async fn connect_turn_or_direct(
    extdisco: &[kerm_meet_rt::ExtDiscoService],
) -> Option<TurnRelay> {
    match TurnRelay::connect_from_extdisco(extdisco).await {
        Ok(relay) => relay,
        Err(err) => {
            warn!(error = %err, "TURN relay allocation failed; continuing with direct ICE-UDP");
            None
        }
    }
}

pub(super) type TurnRecvResult = Result<Option<(SocketAddr, Vec<u8>)>, MeetMediaError>;

pub(super) enum NetPacket {
    Udp(std::io::Result<(usize, SocketAddr)>),
    Turn(TurnRecvResult),
    TurnWrite(Result<(), MeetMediaError>),
}

pub(super) async fn recv_net_packet(
    udp: &UdpSocket,
    udp_buf: &mut [u8],
    turn_relay: &mut Option<TurnRelay>,
) -> NetPacket {
    tokio::select! {
        res = udp.recv_from(udp_buf) => NetPacket::Udp(res),
        ev = poll_turn_io(turn_relay) => match ev {
            TurnIoEvent::Packet(res) => NetPacket::Turn(res),
            TurnIoEvent::WriteFlushed(res) => NetPacket::TurnWrite(res),
        },
    }
}

pub(super) fn handle_turn_result(
    res: TurnRecvResult,
    turn_relay: &mut Option<TurnRelay>,
    peer: &mut VoicePeer,
) {
    match res {
        Ok(Some((peer_addr, data))) => {
            if let Some(relay_addr) = turn_relay.as_ref().map(TurnRelay::relayed_addr) {
                peer.handle_receive(peer_addr, relay_addr, &data, Instant::now());
            }
        }
        Ok(None) => {}
        Err(err) => {
            warn!(error = %err, "TURN relay closed; falling back to direct UDP");
            *turn_relay = None;
            return;
        }
    }
    if let Some(relay) = turn_relay.as_mut()
        && let Err(err) = relay.try_flush_transmits()
    {
        warn!(error = %err, "TURN relay flush failed; falling back to direct UDP");
        *turn_relay = None;
    }
}

pub(super) fn handle_turn_write_result(
    res: Result<(), MeetMediaError>,
    turn_relay: &mut Option<TurnRelay>,
) {
    if let Err(err) = res {
        warn!(error = %err, "TURN relay write failed; falling back to direct UDP");
        *turn_relay = None;
    }
}

pub(super) async fn bind_local_udp() -> Result<UdpSocket, MeetMediaError> {
    // Discover default outbound IPv4 interface so ICE host candidates are routable.
    let probe = UdpSocket::bind("0.0.0.0:0").await?;
    let local_ip = probe
        .connect("1.1.1.1:443")
        .await
        .ok()
        .and_then(|()| probe.local_addr().ok())
        .map(|a| a.ip());
    let bind_addr = local_ip.map_or_else(
        || SocketAddr::from(([127, 0, 0, 1], 0)),
        |ip| SocketAddr::new(ip, 0),
    );
    Ok(UdpSocket::bind(bind_addr).await?)
}

async fn poll_turn_io(turn_relay: &mut Option<TurnRelay>) -> TurnIoEvent {
    if let Some(relay) = turn_relay.as_mut() {
        relay.poll_io().await
    } else {
        std::future::pending().await
    }
}
