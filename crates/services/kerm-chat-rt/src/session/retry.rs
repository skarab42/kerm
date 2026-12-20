//! Bounded per-connection subscription retry queue for Pusher channels.

use std::{collections::HashMap, time::Duration};

use kerm_chat_api::Subdomain;
use tokio::time::Instant;
use tracing::warn;
use uuid::Uuid;

use super::{
    SessionState, WsStream,
    pump::{deadline_after, emit},
    subscribe::{WatchOutcome, retry_subscribe_channel, watch_channel},
};
use crate::{
    RealtimeError,
    event::RealtimeEvent,
    protocol::{IncomingFrame, presence_channel_name},
};

/// Channel subscription target eligible for bounded delayed retry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum RetryTarget {
    /// Static workspace channel (`private-team.*`, `presence-teamUser.*`, `presence-user.*`).
    WorkspaceChannel {
        subdomain: Subdomain,
        channel: String,
    },
    /// Dynamically watched channel (`presence-channel.<channel_id>`).
    WatchedChannel {
        subdomain: Subdomain,
        channel_id: Uuid,
    },
}

impl RetryTarget {
    pub(super) fn channel_name(&self) -> String {
        match self {
            Self::WorkspaceChannel { channel, .. } => channel.clone(),
            Self::WatchedChannel { channel_id, .. } => presence_channel_name(*channel_id),
        }
    }

    pub(super) const fn is_watched(&self) -> bool {
        matches!(self, Self::WatchedChannel { .. })
    }
}

struct PendingRetry {
    target: RetryTarget,
    due_at: Instant,
}

/// Tracks pending delayed channel resubscriptions and per-channel retry budgets for one connection.
#[derive(Default)]
pub(super) struct SubscriptionRetryQueue {
    pending: HashMap<String, PendingRetry>,
    attempts: HashMap<String, u32>,
}

impl SubscriptionRetryQueue {
    /// Schedules `target` for retry after `delay` if its attempt count is below `max_retries`.
    ///
    /// Returns `true` when scheduled, or `false` if the retry budget is exhausted.
    pub(super) fn schedule(
        &mut self,
        target: RetryTarget,
        delay: Duration,
        max_retries: u32,
    ) -> bool {
        if max_retries == 0 {
            return false;
        }
        let key = target.channel_name();
        let used = self.attempts.get(&key).copied().unwrap_or(0);
        if used >= max_retries {
            return false;
        }
        self.attempts.insert(key.clone(), used.saturating_add(1));
        self.pending.insert(
            key,
            PendingRetry {
                target,
                due_at: deadline_after(delay),
            },
        );
        true
    }

    /// Clears pending retry state and resets the retry budget for `channel` after a confirmed subscribe.
    pub(super) fn clear_channel(&mut self, channel: &str) {
        self.pending.remove(channel);
        self.attempts.remove(channel);
    }

    /// Clears any pending retry and attempt budget for dynamically watched channels.
    pub(super) fn clear_watched(&mut self) {
        let watched_keys: Vec<String> = self
            .pending
            .iter()
            .filter(|(_, entry)| entry.target.is_watched())
            .map(|(k, _)| k.clone())
            .collect();
        for key in watched_keys {
            self.pending.remove(&key);
            self.attempts.remove(&key);
        }
    }

    /// Clears the retry budget for a specific watched channel (for example on an explicit `WatchChannel`).
    pub(super) fn reset_watched_channel(&mut self, channel_id: Uuid) {
        let key = presence_channel_name(channel_id);
        self.pending.remove(&key);
        self.attempts.remove(&key);
    }

    /// Returns the earliest pending retry deadline, if any.
    pub(super) fn next_deadline(&self) -> Option<Instant> {
        self.pending.values().map(|entry| entry.due_at).min()
    }

    /// Removes and returns all retries due at or before `now`.
    pub(super) fn take_due(&mut self, now: Instant) -> Vec<RetryTarget> {
        let due_keys: Vec<String> = self
            .pending
            .iter()
            .filter(|(_, entry)| entry.due_at <= now)
            .map(|(k, _)| k.clone())
            .collect();
        let mut due = Vec::with_capacity(due_keys.len());
        for key in due_keys {
            if let Some(entry) = self.pending.remove(&key) {
                due.push(entry.target);
            }
        }
        due
    }

    /// Switches the watched channel and schedules a bounded retry if authorization fails transiently.
    pub(super) async fn watch_and_schedule(
        &mut self,
        ws: &mut WsStream,
        session: &mut SessionState<'_>,
        (socket_id, subdomain, channel_id): (&str, Subdomain, Uuid),
        dropped_events: &mut usize,
    ) -> Result<(), RealtimeError> {
        self.clear_watched();
        self.reset_watched_channel(channel_id);
        match watch_channel(ws, session, socket_id, (subdomain.clone(), channel_id)).await? {
            WatchOutcome::Subscribed | WatchOutcome::Closed => {}
            WatchOutcome::Failed { warning, retryable } => {
                emit(session.tx, warning, dropped_events);
                if retryable {
                    self.schedule(
                        RetryTarget::WatchedChannel {
                            subdomain,
                            channel_id,
                        },
                        session.config.subscription_retry_delay,
                        session.config.max_subscription_retries,
                    );
                }
            }
        }
        Ok(())
    }

    /// Executes all due subscription retries for the current connection.
    pub(super) async fn execute_due(
        &mut self,
        ws: &mut WsStream,
        session: &mut SessionState<'_>,
        socket_id: &str,
        dropped_events: &mut usize,
    ) -> Result<(), RealtimeError> {
        for target in self.take_due(Instant::now()) {
            let (subdomain, channel) = match &target {
                RetryTarget::WorkspaceChannel { subdomain, channel } => {
                    (subdomain.clone(), channel.clone())
                }
                RetryTarget::WatchedChannel {
                    subdomain,
                    channel_id,
                } => {
                    if session.watched_channel.is_some() {
                        continue;
                    }
                    (subdomain.clone(), presence_channel_name(*channel_id))
                }
            };
            match retry_subscribe_channel(ws, session, &subdomain, socket_id, &channel).await? {
                WatchOutcome::Subscribed => {
                    if let RetryTarget::WatchedChannel {
                        subdomain,
                        channel_id,
                    } = target
                    {
                        session.watched_channel = Some((subdomain, channel_id));
                    }
                }
                WatchOutcome::Closed => break,
                WatchOutcome::Failed { warning, retryable } => {
                    emit(session.tx, warning, dropped_events);
                    if retryable {
                        self.schedule(
                            target,
                            session.config.subscription_retry_delay,
                            session.config.max_subscription_retries,
                        );
                    }
                }
            }
        }
        Ok(())
    }

    /// Handles a `pusher:subscription_error` frame by warning and scheduling a bounded resubscribe
    /// when the errored channel belongs to the session's active subscriptions.
    pub(super) fn handle_subscription_error(
        &mut self,
        frame: &IncomingFrame,
        session: &mut SessionState<'_>,
        dropped_events: &mut usize,
    ) {
        let channel_label = frame.channel.as_deref().unwrap_or("<unknown>");
        warn!(
            channel = channel_label,
            data = ?frame.data,
            "Pusher subscription error"
        );
        emit(
            session.tx,
            RealtimeEvent::Warning(format!(
                "Pusher subscription error for {channel_label}: {:?}",
                frame.data
            )),
            dropped_events,
        );
        let Some(channel) = frame.channel.as_deref() else {
            return;
        };
        let target = if let Some((subdomain, channel_id)) = session
            .watched_channel
            .as_ref()
            .filter(|(_, id)| presence_channel_name(*id) == channel)
            .cloned()
        {
            session.watched_channel = None;
            Some(RetryTarget::WatchedChannel {
                subdomain,
                channel_id,
            })
        } else {
            session
                .config
                .subscriptions
                .iter()
                .find(|sub| sub.channel_names().iter().any(|name| name == channel))
                .map(|sub| RetryTarget::WorkspaceChannel {
                    subdomain: sub.subdomain.clone(),
                    channel: channel.to_owned(),
                })
        };
        if let Some(target) = target
            && !self.schedule(
                target,
                session.config.subscription_retry_delay,
                session.config.max_subscription_retries,
            )
        {
            warn!(channel, "exhausted Pusher subscription retries");
        }
    }
}
