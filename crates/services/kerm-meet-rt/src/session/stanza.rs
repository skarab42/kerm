//! Inbound XMPP stanza routing and Jingle IQ validation/acknowledgement.

use tokio::sync::mpsc;
use tracing::{debug, info, warn};

use super::{EXTDISCO_IQ_ID, WsStream, emit_event, send_text, state::SessionState};
use crate::{
    JingleOffer, JingleSourceUpdate, MeetEvent, MeetRtError,
    xml::{IncomingStanza, build_disco_info_result, build_iq_result},
};

pub(super) async fn handle_stanza(
    ws: &mut WsStream,
    event_tx: &mpsc::Sender<MeetEvent>,
    state: &mut SessionState,
    stanza: IncomingStanza,
) -> Result<(), MeetRtError> {
    match stanza {
        IncomingStanza::DiscoInfoQuery { from, id } => {
            debug!(from = %from, "replying to Jicofo disco#info query");
            send_text(ws, &build_disco_info_result(&from, &id)).await?;
        }
        IncomingStanza::Ping { from, id } => {
            send_text(ws, &build_iq_result(&from, &id)).await?;
        }
        stanza => handle_jingle_or_room_stanza(ws, event_tx, state, stanza).await?,
    }
    Ok(())
}

async fn handle_jingle_or_room_stanza(
    ws: &mut WsStream,
    event_tx: &mpsc::Sender<MeetEvent>,
    state: &mut SessionState,
    stanza: IncomingStanza,
) -> Result<(), MeetRtError> {
    let event = match stanza {
        IncomingStanza::JingleOffer(offer) => handle_jingle_offer(ws, state, offer).await?,
        IncomingStanza::JingleSourceAdd {
            from,
            iq_id,
            update,
        } => {
            handle_jingle_source_update(
                ws,
                state,
                SourceUpdateAction::Add,
                JingleSourceIq {
                    from,
                    iq_id,
                    update,
                },
            )
            .await?
        }
        IncomingStanza::JingleSourceRemove {
            from,
            iq_id,
            update,
        } => {
            handle_jingle_source_update(
                ws,
                state,
                SourceUpdateAction::Remove,
                JingleSourceIq {
                    from,
                    iq_id,
                    update,
                },
            )
            .await?
        }
        IncomingStanza::JingleTerminate { from, iq_id, sid } => {
            handle_jingle_terminate(ws, state, &from, &iq_id, sid).await?
        }
        other => stanza_to_event(state, other),
    };
    if let Some(ev) = event {
        let _ = emit_event(event_tx, ev).await;
    }
    Ok(())
}

async fn handle_jingle_offer(
    ws: &mut WsStream,
    state: &mut SessionState,
    offer: JingleOffer,
) -> Result<Option<MeetEvent>, MeetRtError> {
    if !state.accept_jingle_offer(&offer.from, &offer.sid) {
        warn!(
            from = %offer.from,
            sid = %offer.sid,
            "ignoring unauthenticated Jingle session-initiate"
        );
        return Ok(None);
    }
    ack_jingle_iq(ws, &offer.from, &offer.iq_id).await?;
    info!(
        sid = %offer.sid,
        contents = offer.contents.len(),
        "received Jingle session-initiate"
    );
    Ok(Some(MeetEvent::JingleOfferReceived(offer)))
}

#[derive(Clone, Copy)]
enum SourceUpdateAction {
    Add,
    Remove,
}

struct JingleSourceIq {
    from: String,
    iq_id: String,
    update: JingleSourceUpdate,
}

async fn handle_jingle_source_update(
    ws: &mut WsStream,
    state: &SessionState,
    action: SourceUpdateAction,
    iq: JingleSourceIq,
) -> Result<Option<MeetEvent>, MeetRtError> {
    if !state.matches_active_jingle(&iq.from, &iq.update.sid) {
        let action_label = match action {
            SourceUpdateAction::Add => "source-add",
            SourceUpdateAction::Remove => "source-remove",
        };
        warn!(
            from = %iq.from,
            sid = %iq.update.sid,
            "ignoring unauthenticated Jingle {action_label}"
        );
        return Ok(None);
    }
    ack_jingle_iq(ws, &iq.from, &iq.iq_id).await?;
    let event = match action {
        SourceUpdateAction::Add => MeetEvent::JingleSourcesAdded(iq.update),
        SourceUpdateAction::Remove => MeetEvent::JingleSourcesRemoved(iq.update),
    };
    Ok(Some(event))
}

async fn handle_jingle_terminate(
    ws: &mut WsStream,
    state: &mut SessionState,
    from: &str,
    iq_id: &str,
    sid: String,
) -> Result<Option<MeetEvent>, MeetRtError> {
    if !state.accept_jingle_terminate(from, &sid) {
        warn!(from, %sid, "ignoring unauthenticated Jingle session-terminate");
        return Ok(None);
    }
    ack_jingle_iq(ws, from, iq_id).await?;
    Ok(Some(MeetEvent::JingleTerminated { sid }))
}

async fn ack_jingle_iq(ws: &mut WsStream, from: &str, iq_id: &str) -> Result<(), MeetRtError> {
    if !from.is_empty() && !iq_id.is_empty() {
        send_text(ws, &build_iq_result(from, iq_id)).await?;
    }
    Ok(())
}

fn stanza_to_event(state: &mut SessionState, stanza: IncomingStanza) -> Option<MeetEvent> {
    match stanza {
        IncomingStanza::ExtDiscoResult(services) => {
            state.extdisco_settled = true;
            Some(MeetEvent::ExtDiscoServices(services))
        }
        IncomingStanza::IqResult { id } => {
            if state.pending_ping_id.as_deref() == Some(id.as_str()) {
                state.pending_ping_id = None;
            }
            None
        }
        IncomingStanza::IqError { id, message } if id == EXTDISCO_IQ_ID => {
            state.extdisco_settled = true;
            debug!(
                iq_id = %id,
                error = %message,
                "optional TURN/STUN discovery rejected; continuing without relay"
            );
            None
        }
        IncomingStanza::IqError { id, message }
            if state.pending_ping_id.as_deref() == Some(id.as_str()) =>
        {
            state.pending_ping_id = None;
            debug!(
                iq_id = %id,
                error = %message,
                "XMPP server replied with IQ error to keepalive ping; connection alive"
            );
            None
        }
        IncomingStanza::IqError { message, .. } | IncomingStanza::Error(message) => {
            Some(MeetEvent::Error(message))
        }
        IncomingStanza::Presence(p) => state.apply_presence(p),
        IncomingStanza::GroupChatMessage { from, body } => {
            Some(state.build_chat_event(&from, body))
        }
        IncomingStanza::MessageError { body, reason } => {
            Some(MeetEvent::MessageSendFailed { body, reason })
        }
        _ => None,
    }
}
