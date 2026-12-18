//! Typed per-channel notification preferences (`ChannelMember.notify_props`).

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

macro_rules! impl_wire_enum {
    ($ty:ty, [$(($variant:ident, $wire:literal)),+ $(,)?]) => {
        impl $ty {
            /// All variants in cycle order.
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            /// Returns the wire string representation.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $wire,)+
                }
            }

            /// Parses a wire string representation into [`Self`].
            #[must_use]
            pub fn parse(raw: &str) -> Option<Self> {
                match raw.trim().to_ascii_lowercase().as_str() {
                    $($wire => Some(Self::$variant),)+
                    _ => None,
                }
            }

            /// Cycles to the next or previous variant.
            #[must_use]
            pub const fn cycle(self, delta: isize) -> Self {
                cycle_variant(Self::ALL, self as usize, delta)
            }
        }
    };
}

/// Per-channel unread/mute preference for `notify_props.mark_unread`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelMarkUnread {
    /// Unmuted: mark channel unread on all new messages (`"all"`).
    #[default]
    All,
    /// Muted: only surface direct mentions (`"mention"`).
    Mention,
}

impl_wire_enum!(ChannelMarkUnread, [(All, "all"), (Mention, "mention")]);

/// Per-channel notification level for `notify_props.desktop` and `notify_props.push`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelNotifyLevel {
    /// Inherit global default notification setting (`"default"`).
    #[default]
    Default,
    /// Notify on every new message (`"all"`).
    All,
    /// Notify only on mentions (`"mention"`).
    Mention,
    /// Never notify (`"none"`).
    None,
}

impl_wire_enum!(
    ChannelNotifyLevel,
    [
        (Default, "default"),
        (All, "all"),
        (Mention, "mention"),
        (None, "none"),
    ]
);

/// Per-channel thread reply notification preference for `notify_props.desktop_threads`
/// and `notify_props.push_threads`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelThreadNotify {
    /// Notify on followed thread replies (`"all"`).
    #[default]
    All,
    /// Do not notify on thread replies (`"none"`).
    None,
}

impl_wire_enum!(ChannelThreadNotify, [(All, "all"), (None, "none")]);

/// Per-channel `@channel` / `@all` / `@here` suppression for `notify_props.ignore_channel_mentions`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelIgnoreMentions {
    /// Follow default behavior (`"default"`).
    #[default]
    Default,
    /// Ignore `@channel`, `@all`, and `@here` (`"on"`).
    On,
    /// Explicitly allow `@channel`, `@all`, and `@here` (`"off"`).
    Off,
}

impl_wire_enum!(
    ChannelIgnoreMentions,
    [(Default, "default"), (On, "on"), (Off, "off")]
);

/// Per-channel thread auto-follow preference for `notify_props.channel_auto_follow_threads`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelAutoFollowThreads {
    /// Do not automatically follow threads in this channel (`"off"`).
    #[default]
    Off,
    /// Automatically follow every new thread in this channel (`"on"`).
    On,
}

impl_wire_enum!(ChannelAutoFollowThreads, [(Off, "off"), (On, "on")]);

/// Typed snapshot of per-channel notification preferences stored in `ChannelMember.notify_props`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChannelNotifyProps {
    /// Unread/mute mode (`"all"` or `"mention"`).
    pub mark_unread: ChannelMarkUnread,
    /// Desktop notification level (`"default"`, `"all"`, `"mention"`, or `"none"`).
    pub desktop: ChannelNotifyLevel,
    /// Desktop thread reply notification preference (`"all"` or `"none"`).
    pub desktop_threads: ChannelThreadNotify,
    /// Mobile push notification level (`"default"`, `"all"`, `"mention"`, or `"none"`).
    pub push: ChannelNotifyLevel,
    /// Mobile push thread reply notification preference (`"all"` or `"none"`).
    pub push_threads: ChannelThreadNotify,
    /// Whether `@channel` / `@all` / `@here` mentions are ignored (`"default"`, `"on"`, or `"off"`).
    pub ignore_channel_mentions: ChannelIgnoreMentions,
    /// Whether new threads in this channel are automatically followed (`"off"` or `"on"`).
    pub channel_auto_follow_threads: ChannelAutoFollowThreads,
}

impl ChannelNotifyProps {
    /// Parses typed preferences from a raw `ChannelMember.notify_props` map, falling back to
    /// defaults for missing or unrecognized values.
    #[must_use]
    pub fn from_map(map: &BTreeMap<String, Value>) -> Self {
        let get_str = |key: &str| map.get(key).and_then(Value::as_str);
        Self {
            mark_unread: get_str("mark_unread")
                .and_then(ChannelMarkUnread::parse)
                .unwrap_or_default(),
            desktop: get_str("desktop")
                .and_then(ChannelNotifyLevel::parse)
                .unwrap_or_default(),
            desktop_threads: get_str("desktop_threads")
                .and_then(ChannelThreadNotify::parse)
                .unwrap_or_default(),
            push: get_str("push")
                .and_then(ChannelNotifyLevel::parse)
                .unwrap_or_default(),
            push_threads: get_str("push_threads")
                .and_then(ChannelThreadNotify::parse)
                .unwrap_or_default(),
            ignore_channel_mentions: get_str("ignore_channel_mentions")
                .and_then(ChannelIgnoreMentions::parse)
                .unwrap_or_default(),
            channel_auto_follow_threads: get_str("channel_auto_follow_threads")
                .and_then(ChannelAutoFollowThreads::parse)
                .unwrap_or_default(),
        }
    }

    /// Writes all 7 typed fields into `map`, preserving any other server keys (such as `email`).
    pub fn apply_to_map(self, map: &mut BTreeMap<String, Value>) {
        insert_prop(map, "mark_unread", self.mark_unread.as_str());
        insert_prop(map, "desktop", self.desktop.as_str());
        insert_prop(map, "desktop_threads", self.desktop_threads.as_str());
        insert_prop(map, "push", self.push.as_str());
        insert_prop(map, "push_threads", self.push_threads.as_str());
        insert_prop(
            map,
            "ignore_channel_mentions",
            self.ignore_channel_mentions.as_str(),
        );
        insert_prop(
            map,
            "channel_auto_follow_threads",
            self.channel_auto_follow_threads.as_str(),
        );
    }

    /// Returns `true` when the channel is muted (`mark_unread == ChannelMarkUnread::Mention`).
    #[must_use]
    pub const fn is_muted(self) -> bool {
        matches!(self.mark_unread, ChannelMarkUnread::Mention)
    }
}

/// Request body for `PUT /api/v4/channels/:channelId/members/:userId/notify_props`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct UpdateChannelNotifyPropsRequest {
    /// Target channel UUID.
    pub channel_id: Uuid,
    /// Target member user UUID.
    pub user_id: Uuid,
    /// Optional `mark_unread` value (`"all"` or `"mention"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark_unread: Option<ChannelMarkUnread>,
    /// Optional `desktop` value (`"default"`, `"all"`, `"mention"`, or `"none"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub desktop: Option<ChannelNotifyLevel>,
    /// Optional `desktop_threads` value (`"all"` or `"none"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub desktop_threads: Option<ChannelThreadNotify>,
    /// Optional `push` value (`"default"`, `"all"`, `"mention"`, or `"none"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub push: Option<ChannelNotifyLevel>,
    /// Optional `push_threads` value (`"all"` or `"none"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub push_threads: Option<ChannelThreadNotify>,
    /// Optional `ignore_channel_mentions` value (`"default"`, `"on"`, or `"off"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ignore_channel_mentions: Option<ChannelIgnoreMentions>,
    /// Optional `channel_auto_follow_threads` value (`"off"` or `"on"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_auto_follow_threads: Option<ChannelAutoFollowThreads>,
}

impl UpdateChannelNotifyPropsRequest {
    /// Builds a request that updates only `mark_unread` for quick mute/unmute actions.
    #[must_use]
    pub const fn for_mute(channel_id: Uuid, user_id: Uuid, muted: bool) -> Self {
        let mark_unread = if muted {
            ChannelMarkUnread::Mention
        } else {
            ChannelMarkUnread::All
        };
        Self {
            channel_id,
            user_id,
            mark_unread: Some(mark_unread),
            desktop: None,
            desktop_threads: None,
            push: None,
            push_threads: None,
            ignore_channel_mentions: None,
            channel_auto_follow_threads: None,
        }
    }

    /// Builds a full request carrying all 7 per-channel notification preferences.
    #[must_use]
    pub const fn from_props(channel_id: Uuid, user_id: Uuid, props: ChannelNotifyProps) -> Self {
        Self {
            channel_id,
            user_id,
            mark_unread: Some(props.mark_unread),
            desktop: Some(props.desktop),
            desktop_threads: Some(props.desktop_threads),
            push: Some(props.push),
            push_threads: Some(props.push_threads),
            ignore_channel_mentions: Some(props.ignore_channel_mentions),
            channel_auto_follow_threads: Some(props.channel_auto_follow_threads),
        }
    }

    /// Applies every present (`Some`) field from this request into a raw `notify_props` map,
    /// preserving untouched and unknown server keys.
    pub fn apply_to_map(&self, map: &mut BTreeMap<String, Value>) {
        if let Some(v) = self.mark_unread {
            insert_prop(map, "mark_unread", v.as_str());
        }
        if let Some(v) = self.desktop {
            insert_prop(map, "desktop", v.as_str());
        }
        if let Some(v) = self.desktop_threads {
            insert_prop(map, "desktop_threads", v.as_str());
        }
        if let Some(v) = self.push {
            insert_prop(map, "push", v.as_str());
        }
        if let Some(v) = self.push_threads {
            insert_prop(map, "push_threads", v.as_str());
        }
        if let Some(v) = self.ignore_channel_mentions {
            insert_prop(map, "ignore_channel_mentions", v.as_str());
        }
        if let Some(v) = self.channel_auto_follow_threads {
            insert_prop(map, "channel_auto_follow_threads", v.as_str());
        }
    }
}

fn insert_prop(map: &mut BTreeMap<String, Value>, key: &str, val: &str) {
    map.insert(key.to_owned(), Value::String(val.to_owned()));
}

const fn cycle_variant<T: Copy>(variants: &[T], idx: usize, delta: isize) -> T {
    let len = variants.len();
    let step = delta.unsigned_abs() % len;
    let next = if delta >= 0 {
        (idx + step) % len
    } else {
        (idx + len - step) % len
    };
    variants[next]
}
