//! Pusher channel authorization and subscription management.

use futures_util::SinkExt;
use kerm_chat_api::{ApiError, Subdomain};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tracing::warn;
use uuid::Uuid;

use super::{RealtimeCommand, SessionState, WsStream, send_event};
use crate::{
    RealtimeError,
    event::RealtimeEvent,
    protocol::{encode_subscribe, encode_unsubscribe, presence_channel_name},
};

pub(super) enum WatchOutcome {
    Subscribed,
    Closed,
    Failed {
        warning: RealtimeEvent,
        retryable: bool,
    },
}

enum SubscribeOutcome {
    Subscribed,
    Forbidden(ApiError),
    Closed,
}

const fn is_forbidden_auth_error(err: &ApiError) -> bool {
    matches!(err, ApiError::Forbidden { .. })
}

const fn is_transient_auth_error(err: &ApiError) -> bool {
    matches!(
        err,
        ApiError::Transport(_)
            | ApiError::RateLimited { .. }
            | ApiError::HttpStatus {
                status: 408 | 429 | 500..=599,
                ..
            }
    )
}

fn auth_warning(channel: &str, err: &ApiError) -> RealtimeEvent {
    RealtimeEvent::Warning(format!("failed to authorize {channel}: {err}"))
}

pub(super) async fn watch_channel(
    ws: &mut WsStream,
    session: &mut SessionState<'_>,
    socket_id: &str,
    (subdomain, channel_id): (Subdomain, Uuid),
) -> Result<WatchOutcome, RealtimeError> {
    if let Some((_, prev_id)) = session.watched_channel {
        if prev_id == channel_id {
            return Ok(WatchOutcome::Subscribed);
        }
        let unsub = encode_unsubscribe(&presence_channel_name(prev_id))?;
        ws.send(Message::Text(unsub.into())).await?;
        session.watched_channel = None;
    }
    let ch = presence_channel_name(channel_id);
    let outcome = retry_subscribe_channel(ws, session, &subdomain, socket_id, &ch).await?;
    if matches!(outcome, WatchOutcome::Subscribed) {
        session.watched_channel = Some((subdomain, channel_id));
    }
    Ok(outcome)
}

/// Attempts to authorize and subscribe to a single channel without aborting the connection on
/// authorization errors, classifying failures as transient (retryable) or permanent.
pub(super) async fn retry_subscribe_channel(
    ws: &mut WsStream,
    session: &SessionState<'_>,
    subdomain: &Subdomain,
    socket_id: &str,
    channel: &str,
) -> Result<WatchOutcome, RealtimeError> {
    match subscribe_one(ws, session, subdomain, socket_id, channel).await {
        Ok(SubscribeOutcome::Subscribed) => Ok(WatchOutcome::Subscribed),
        Ok(SubscribeOutcome::Forbidden(err)) => Ok(WatchOutcome::Failed {
            warning: auth_warning(channel, &err),
            retryable: false,
        }),
        Ok(SubscribeOutcome::Closed) => Ok(WatchOutcome::Closed),
        Err(RealtimeError::Authorization(err)) => {
            warn!(%channel, error = %err, "broadcasting auth failed");
            let retryable = is_transient_auth_error(&err);
            Ok(WatchOutcome::Failed {
                warning: auth_warning(channel, &err),
                retryable,
            })
        }
        Err(err) => Err(err),
    }
}

/// Applies any `WatchChannel` commands queued while disconnected so reconnect subscribes
/// directly to the latest target channel without churning the previous one.
fn drain_queued_watch_commands(
    session: &mut SessionState<'_>,
    cmd_rx: &mut mpsc::Receiver<RealtimeCommand>,
) {
    while let Ok(cmd) = cmd_rx.try_recv() {
        if let RealtimeCommand::WatchChannel {
            subdomain,
            channel_id,
        } = cmd
        {
            session.watched_channel = Some((subdomain, channel_id));
        }
    }
}

pub(super) async fn resubscribe_watched_channel(
    ws: &mut WsStream,
    session: &mut SessionState<'_>,
    cmd_rx: &mut mpsc::Receiver<RealtimeCommand>,
    socket_id: &str,
) -> Result<bool, RealtimeError> {
    if session.watched_channel.is_some() {
        drain_queued_watch_commands(session, cmd_rx);
    }
    if let Some((subdomain, channel_id)) = session.watched_channel.clone() {
        let ch = presence_channel_name(channel_id);
        match subscribe_one(ws, session, &subdomain, socket_id, &ch).await? {
            SubscribeOutcome::Subscribed => {}
            SubscribeOutcome::Forbidden(err) => {
                session.watched_channel = None;
                if !send_event(session.tx, auth_warning(&ch, &err)).await {
                    return Ok(false);
                }
            }
            SubscribeOutcome::Closed => return Ok(false),
        }
    }
    Ok(true)
}

pub(super) async fn subscribe_all(
    ws: &mut WsStream,
    session: &SessionState<'_>,
    socket_id: &str,
) -> Result<bool, RealtimeError> {
    for sub in &session.config.subscriptions {
        for channel in sub.channel_names() {
            match subscribe_one(ws, session, &sub.subdomain, socket_id, &channel).await? {
                SubscribeOutcome::Subscribed => {}
                SubscribeOutcome::Forbidden(err) => {
                    if !send_event(session.tx, auth_warning(&channel, &err)).await {
                        return Ok(false);
                    }
                }
                SubscribeOutcome::Closed => return Ok(false),
            }
        }
    }
    Ok(true)
}

async fn subscribe_one(
    ws: &mut WsStream,
    session: &SessionState<'_>,
    subdomain: &Subdomain,
    socket_id: &str,
    channel: &str,
) -> Result<SubscribeOutcome, RealtimeError> {
    let auth_result = tokio::select! {
        biased;
        () = session.tx.closed() => return Ok(SubscribeOutcome::Closed),
        res = session.api.authorize_broadcasting_channel(subdomain, socket_id, channel) => res,
    };
    match auth_result {
        Ok(auth) => {
            let payload = encode_subscribe(channel, &auth)?;
            ws.send(Message::Text(payload.into())).await?;
            Ok(SubscribeOutcome::Subscribed)
        }
        Err(err) if is_forbidden_auth_error(&err) => {
            warn!(%channel, error = %err, "broadcasting auth forbidden");
            Ok(SubscribeOutcome::Forbidden(err))
        }
        Err(err) => Err(RealtimeError::Authorization(err)),
    }
}
