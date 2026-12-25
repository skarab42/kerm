//! DM and Group Message (GM) sidebar visibility preferences (`direct_channel_show` /
//! `group_channel_show`).

use std::collections::HashSet;

use kerm_chat_api::models::{
    channel::{Channel, ChannelType},
    user::UserPreference,
};
use tracing::debug;
use uuid::Uuid;

use crate::model::dm_peer_id;

/// Mattermost/kChat user preference category controlling 1-on-1 DM sidebar visibility
/// (keyed by peer user UUID, or `me_id` for a Self-DM).
pub const DIRECT_CHANNEL_SHOW_CATEGORY: &str = "direct_channel_show";

/// Mattermost/kChat user preference category controlling Group Message sidebar visibility
/// (keyed by GM channel UUID).
pub const GROUP_CHANNEL_SHOW_CATEGORY: &str = "group_channel_show";

/// DM or Group Message sidebar visibility delta parsed from a `direct_channel_show` or
/// `group_channel_show` user preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationVisibilityUpdate {
    /// Visibility change for a 1-on-1 DM identified by its peer user UUID (or `me_id` for Self-DM).
    DirectPeer {
        /// Peer user UUID.
        peer_id: Uuid,
        /// `true` when the DM should be shown in the sidebar; `false` when hidden.
        visible: bool,
    },
    /// Visibility change for a group message channel identified by its channel UUID.
    GroupChannel {
        /// Group message channel UUID.
        channel_id: Uuid,
        /// `true` when the GM should be shown in the sidebar; `false` when hidden.
        visible: bool,
    },
}

impl ConversationVisibilityUpdate {
    /// Returns a copy of this update with its `visible` flag overridden.
    #[must_use]
    pub const fn with_visible(self, visible: bool) -> Self {
        match self {
            Self::DirectPeer { peer_id, .. } => Self::DirectPeer { peer_id, visible },
            Self::GroupChannel { channel_id, .. } => Self::GroupChannel {
                channel_id,
                visible,
            },
        }
    }
}

/// Set of 1-on-1 DM peers and group message channels explicitly hidden from the sidebar via
/// `direct_channel_show` / `group_channel_show` user preferences.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HiddenConversations {
    /// Peer user UUIDs whose 1-on-1 DM is hidden (`direct_channel_show = "false"`).
    /// For a Self-DM, this contains `me_id`.
    pub hidden_direct_peers: HashSet<Uuid>,
    /// Group message channel UUIDs that are hidden (`group_channel_show = "false"`).
    pub hidden_group_channels: HashSet<Uuid>,
}

impl HiddenConversations {
    /// Returns `true` when `channel` is explicitly hidden from the sidebar.
    ///
    /// Public and private channels are never hidden by DM/GM visibility preferences.
    #[must_use]
    pub fn is_channel_hidden(&self, channel: &Channel, me_id: Option<Uuid>) -> bool {
        match channel.kind {
            ChannelType::Direct => dm_peer_id(&channel.name, me_id)
                .is_some_and(|peer| self.hidden_direct_peers.contains(&peer)),
            ChannelType::Group => self.hidden_group_channels.contains(&channel.id),
            ChannelType::Public | ChannelType::Private => false,
        }
    }

    /// Updates the hidden state of a 1-on-1 DM peer, returning `true` if the set changed.
    pub fn set_direct_peer_hidden(&mut self, peer_id: Uuid, hidden: bool) -> bool {
        set_hidden_id(&mut self.hidden_direct_peers, peer_id, hidden)
    }

    /// Updates the hidden state of a group message channel, returning `true` if the set changed.
    pub fn set_group_channel_hidden(&mut self, channel_id: Uuid, hidden: bool) -> bool {
        set_hidden_id(&mut self.hidden_group_channels, channel_id, hidden)
    }

    /// Updates the hidden state of `channel`, returning `true` if the visibility set changed.
    ///
    /// Returns `false` for public/private channels or malformed DM channel names.
    pub fn set_channel_hidden(
        &mut self,
        channel: &Channel,
        me_id: Option<Uuid>,
        hidden: bool,
    ) -> bool {
        match channel.kind {
            ChannelType::Direct => dm_peer_id(&channel.name, me_id)
                .is_some_and(|peer| self.set_direct_peer_hidden(peer, hidden)),
            ChannelType::Group => self.set_group_channel_hidden(channel.id, hidden),
            ChannelType::Public | ChannelType::Private => false,
        }
    }
    /// Applies a [`ConversationVisibilityUpdate`] to this set, returning `true` if it changed.
    pub fn apply_visibility_update(&mut self, update: ConversationVisibilityUpdate) -> bool {
        match update {
            ConversationVisibilityUpdate::DirectPeer { peer_id, visible } => {
                self.set_direct_peer_hidden(peer_id, !visible)
            }
            ConversationVisibilityUpdate::GroupChannel {
                channel_id,
                visible,
            } => self.set_group_channel_hidden(channel_id, !visible),
        }
    }
}

fn set_hidden_id(set: &mut HashSet<Uuid>, id: Uuid, hidden: bool) -> bool {
    if hidden {
        set.insert(id)
    } else {
        set.remove(&id)
    }
}

/// Parses a single `direct_channel_show` or `group_channel_show` [`UserPreference`] into a
/// [`ConversationVisibilityUpdate`].
///
/// Returns `None` for unrelated categories or malformed UUID names (logged at `debug`).
#[must_use]
pub fn parse_conversation_visibility_pref(
    pref: &UserPreference,
) -> Option<ConversationVisibilityUpdate> {
    let is_direct = match pref.category.as_str() {
        DIRECT_CHANNEL_SHOW_CATEGORY => true,
        GROUP_CHANNEL_SHOW_CATEGORY => false,
        _ => return None,
    };
    let id = Uuid::parse_str(pref.name.trim())
        .inspect_err(|err| {
            debug!(
                category = %pref.category,
                error = %err,
                "ignoring invalid conversation visibility preference UUID"
            );
        })
        .ok()?;
    let visible = !pref.value.trim().eq_ignore_ascii_case("false");
    Some(if is_direct {
        ConversationVisibilityUpdate::DirectPeer {
            peer_id: id,
            visible,
        }
    } else {
        ConversationVisibilityUpdate::GroupChannel {
            channel_id: id,
            visible,
        }
    })
}

/// Parses `direct_channel_show` and `group_channel_show` preferences into a
/// [`HiddenConversations`] set.
///
/// Entries are processed in slice order so later entries win if duplicates exist. Absent
/// preferences default to visible; `"false"` (case-insensitive, trimmed) marks a conversation
/// hidden; invalid UUID names are logged at `debug` and ignored.
#[must_use]
pub fn parse_hidden_conversations(prefs: &[UserPreference]) -> HiddenConversations {
    let mut hidden = HiddenConversations::default();
    for update in prefs.iter().filter_map(parse_conversation_visibility_pref) {
        hidden.apply_visibility_update(update);
    }
    hidden
}

/// Builds the [`UserPreference`] payload to show (`visible = true`) or hide (`visible = false`)
/// a 1-on-1 DM or group message channel in the sidebar.
///
/// Returns `None` for public/private channels or malformed DM channel names.
#[must_use]
pub fn build_conversation_visibility_pref(
    channel: &Channel,
    me_id: Uuid,
    visible: bool,
) -> Option<UserPreference> {
    let value = if visible { "true" } else { "false" }.to_owned();
    match channel.kind {
        ChannelType::Direct => {
            let peer_id = dm_peer_id(&channel.name, Some(me_id))?;
            Some(UserPreference {
                user_id: me_id,
                category: DIRECT_CHANNEL_SHOW_CATEGORY.to_owned(),
                name: peer_id.to_string(),
                value,
            })
        }
        ChannelType::Group => Some(UserPreference {
            user_id: me_id,
            category: GROUP_CHANNEL_SHOW_CATEGORY.to_owned(),
            name: channel.id.to_string(),
            value,
        }),
        ChannelType::Public | ChannelType::Private => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn channel(id: Uuid, kind: &str, name: &str) -> Result<Channel, serde_json::Error> {
        serde_json::from_value(json!({
            "id": id,
            "team_id": Uuid::from_u128(1),
            "type": kind,
            "display_name": "",
            "name": name,
        }))
    }

    fn pref(user_id: Uuid, category: &str, name: &str, value: &str) -> UserPreference {
        UserPreference {
            user_id,
            category: category.to_owned(),
            name: name.to_owned(),
            value: value.to_owned(),
        }
    }

    #[test]
    fn parse_hidden_conversations_handles_dm_and_self_dm_last_wins() -> Result<(), serde_json::Error>
    {
        let (me, hidden, reopened, absent) = (
            Uuid::from_u128(10),
            Uuid::from_u128(11),
            Uuid::from_u128(12),
            Uuid::from_u128(13),
        );
        let dm_pref = |name: &str, val: &str| pref(me, DIRECT_CHANNEL_SHOW_CATEGORY, name, val);
        let prefs = vec![
            dm_pref(&hidden.to_string(), " FALSE "),
            dm_pref(&reopened.to_string(), "false"),
            dm_pref(&reopened.to_string(), "true"),
            dm_pref(&me.to_string(), "false"),
            dm_pref("not-a-uuid", "false"),
            pref(me, "sidebar_settings", "show_unread_section", "false"),
        ];
        let parsed = parse_hidden_conversations(&prefs);

        assert!(parsed.is_channel_hidden(
            &channel(Uuid::from_u128(100), "D", &format!("{me}__{hidden}"))?,
            Some(me)
        ));
        assert!(!parsed.is_channel_hidden(
            &channel(Uuid::from_u128(101), "D", &format!("{me}__{reopened}"))?,
            Some(me)
        ));
        assert!(!parsed.is_channel_hidden(
            &channel(Uuid::from_u128(102), "D", &format!("{me}__{absent}"))?,
            Some(me)
        ));
        assert!(parsed.is_channel_hidden(
            &channel(Uuid::from_u128(103), "D", &format!("{me}__{me}"))?,
            Some(me)
        ));
        Ok(())
    }

    #[test]
    fn parse_hidden_conversations_handles_gm_and_ignores_public_or_private()
    -> Result<(), serde_json::Error> {
        let (me, gm_hidden_id, gm_shown_id) = (
            Uuid::from_u128(10),
            Uuid::from_u128(20),
            Uuid::from_u128(21),
        );
        let gm_pref = |name: &str, val: &str| pref(me, GROUP_CHANNEL_SHOW_CATEGORY, name, val);
        let prefs = vec![
            gm_pref(&gm_hidden_id.to_string(), "false"),
            gm_pref(&gm_shown_id.to_string(), "true"),
            gm_pref("bad-uuid", "false"),
        ];
        let parsed = parse_hidden_conversations(&prefs);

        assert!(parsed.is_channel_hidden(&channel(gm_hidden_id, "G", "gm-1")?, Some(me)));
        assert!(!parsed.is_channel_hidden(&channel(gm_shown_id, "G", "gm-2")?, Some(me)));
        assert!(!parsed.is_channel_hidden(&channel(gm_hidden_id, "O", "general")?, Some(me)));
        assert!(!parsed.is_channel_hidden(&channel(gm_hidden_id, "P", "secret")?, Some(me)));
        Ok(())
    }

    #[test]
    fn set_channel_hidden_and_build_pref_cover_all_channel_types() -> Result<(), serde_json::Error>
    {
        let me = Uuid::from_u128(10);
        let peer = Uuid::from_u128(11);
        let gm_id = Uuid::from_u128(20);

        let dm = channel(Uuid::from_u128(100), "D", &format!("{me}__{peer}"))?;
        let self_dm = channel(Uuid::from_u128(101), "D", &format!("{me}__{me}"))?;
        let gm = channel(gm_id, "G", "gm-hash")?;
        let pub_ch = channel(Uuid::from_u128(102), "O", "general")?;

        let mut hidden = HiddenConversations::default();
        assert!(hidden.set_channel_hidden(&dm, Some(me), true));
        assert!(!hidden.set_channel_hidden(&dm, Some(me), true));
        assert!(hidden.is_channel_hidden(&dm, Some(me)));
        assert!(hidden.set_channel_hidden(&dm, Some(me), false));
        assert!(!hidden.is_channel_hidden(&dm, Some(me)));

        assert!(hidden.set_channel_hidden(&gm, Some(me), true));
        assert!(hidden.is_channel_hidden(&gm, Some(me)));
        assert!(!hidden.set_channel_hidden(&pub_ch, Some(me), true));

        assert_eq!(
            build_conversation_visibility_pref(&dm, me, false),
            Some(pref(
                me,
                DIRECT_CHANNEL_SHOW_CATEGORY,
                &peer.to_string(),
                "false"
            ))
        );
        assert_eq!(
            build_conversation_visibility_pref(&self_dm, me, true),
            Some(pref(
                me,
                DIRECT_CHANNEL_SHOW_CATEGORY,
                &me.to_string(),
                "true"
            ))
        );
        assert_eq!(
            build_conversation_visibility_pref(&gm, me, false),
            Some(pref(
                me,
                GROUP_CHANNEL_SHOW_CATEGORY,
                &gm_id.to_string(),
                "false"
            ))
        );
        assert_eq!(build_conversation_visibility_pref(&pub_ch, me, false), None);
        Ok(())
    }
}
