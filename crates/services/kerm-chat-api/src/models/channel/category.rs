//! Sidebar channel category models and request payloads.

use serde::{Deserialize, Deserializer, Serialize};
use tracing::debug;
use uuid::Uuid;

use crate::quirks::{null_or_default, optional_uuid};

/// Per-category sidebar channel sorting mode.
///
/// Wire values match Infomaniak kChat / Mattermost: `""` (inherit default), `"manual"`,
/// `"alpha"`, and `"recent"`. Unknown or `null` values deserialize tolerantly to
/// [`CategorySorting::Default`] so workspace loading never fails on future server modes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
pub enum CategorySorting {
    /// Inherit the default sorting for the category kind (`""`).
    #[default]
    #[serde(rename = "")]
    Default,
    /// Preserve manual drag-and-drop server order (`"manual"`).
    #[serde(rename = "manual")]
    Manual,
    /// Sort alphabetically by channel display label (`"alpha"`).
    #[serde(rename = "alpha")]
    Alphabetical,
    /// Sort by most recent post activity (`"recent"`).
    #[serde(rename = "recent")]
    Recent,
}

impl CategorySorting {
    /// Returns the exact wire string expected by kChat (`""`, `"manual"`, `"alpha"`, `"recent"`).
    #[must_use]
    pub const fn as_wire_str(self) -> &'static str {
        match self.explicit_wire_str() {
            Some(wire) => wire,
            None => "",
        }
    }

    const fn explicit_wire_str(self) -> Option<&'static str> {
        match self {
            Self::Default => None,
            Self::Manual => Some("manual"),
            Self::Alphabetical => Some("alpha"),
            Self::Recent => Some("recent"),
        }
    }
}

impl<'de> Deserialize<'de> for CategorySorting {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = Option::<String>::deserialize(deserializer)?;
        Ok(match raw.as_deref().map(str::trim) {
            None | Some("") => Self::Default,
            Some("manual") => Self::Manual,
            Some("alpha") => Self::Alphabetical,
            Some("recent") => Self::Recent,
            Some(other) => {
                debug!(
                    raw = other,
                    "ignoring unknown category sorting mode; defaulting to Default"
                );
                Self::Default
            }
        })
    }
}

/// Sidebar channel category returned by `GET /api/v4/users/me/teams/:teamId/channels/categories`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ChannelCategory {
    /// Category identifier.
    pub id: String,
    /// Owner user UUID (present on kChat category responses).
    #[serde(default, deserialize_with = "optional_uuid")]
    pub user_id: Option<Uuid>,
    /// Parent team UUID (present on kChat category responses).
    #[serde(default, deserialize_with = "optional_uuid")]
    pub team_id: Option<Uuid>,
    /// Category kind (`favorites`, `channels`, `direct_messages`, `custom`, etc.).
    #[serde(rename = "type")]
    pub kind: String,
    /// Display label.
    pub display_name: String,
    /// Ordered channel UUIDs in this category.
    #[serde(default, deserialize_with = "null_or_default")]
    pub channel_ids: Vec<Uuid>,
    /// Whether the category is muted.
    #[serde(default, deserialize_with = "null_or_default")]
    pub muted: bool,
    /// Whether the category is collapsed.
    #[serde(default, deserialize_with = "null_or_default")]
    pub collapsed: bool,
    /// Per-category channel sorting preference.
    #[serde(default)]
    pub sorting: CategorySorting,
}

impl ChannelCategory {
    /// Builds an [`UpdateChannelCategoryRequest`] preserving all existing category fields
    /// (including `sorting`), falling back to `default_user_id` / `default_team_id` when absent
    /// on the category and applying optional `collapsed` / `muted` overrides.
    #[must_use]
    pub fn to_update_request(
        &self,
        default_user_id: Uuid,
        default_team_id: Uuid,
        collapsed: Option<bool>,
        muted: Option<bool>,
    ) -> UpdateChannelCategoryRequest {
        UpdateChannelCategoryRequest {
            id: self.id.clone(),
            user_id: self.user_id.unwrap_or(default_user_id),
            team_id: self.team_id.unwrap_or(default_team_id),
            kind: self.kind.clone(),
            display_name: self.display_name.clone(),
            collapsed: collapsed.unwrap_or(self.collapsed),
            muted: muted.unwrap_or(self.muted),
            sorting: self.sorting,
            channel_ids: self.channel_ids.clone(),
        }
    }
}

/// Request body for `POST /api/v4/users/me/teams/:teamId/channels/categories`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CreateChannelCategoryRequest {
    /// Owner user UUID.
    pub user_id: Uuid,
    /// Parent team UUID.
    pub team_id: Uuid,
    /// Category display label.
    pub display_name: String,
    /// Category kind (typically `"custom"`).
    #[serde(rename = "type")]
    pub kind: String,
    /// Optional initial ordered channel UUIDs in this category.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub channel_ids: Vec<Uuid>,
}

impl CreateChannelCategoryRequest {
    /// Builds a request to create a `"custom"` sidebar category.
    #[must_use]
    pub fn custom(
        user_id: Uuid,
        team_id: Uuid,
        display_name: impl Into<String>,
        channel_ids: Vec<Uuid>,
    ) -> Self {
        Self {
            user_id,
            team_id,
            display_name: display_name.into(),
            kind: "custom".to_owned(),
            channel_ids,
        }
    }
}

/// Request body for `PUT /api/v4/users/me/teams/:teamId/channels/categories/:categoryId` and
/// `PUT /api/v4/users/me/teams/:teamId/channels/categories`.
///
/// kChat's Laravel validation requires both `collapsed` and `muted` alongside the category metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateChannelCategoryRequest {
    /// Category identifier.
    pub id: String,
    /// Owner user UUID.
    pub user_id: Uuid,
    /// Parent team UUID.
    pub team_id: Uuid,
    /// Category kind (`custom`, etc.).
    #[serde(rename = "type")]
    pub kind: String,
    /// Display label.
    pub display_name: String,
    /// Whether the category is collapsed.
    pub collapsed: bool,
    /// Whether the category is muted.
    pub muted: bool,
    /// Per-category channel sorting preference.
    pub sorting: CategorySorting,
    /// Ordered channel UUIDs in this category.
    pub channel_ids: Vec<Uuid>,
}

impl UpdateChannelCategoryRequest {
    /// Overrides the category `display_name`.
    #[must_use]
    pub fn with_display_name(mut self, display_name: impl Into<String>) -> Self {
        self.display_name = display_name.into();
        self
    }

    /// Overrides the category `sorting` mode.
    #[must_use]
    pub const fn with_sorting(mut self, sorting: CategorySorting) -> Self {
        self.sorting = sorting;
        self
    }

    /// Overrides the category `channel_ids`.
    #[must_use]
    pub fn with_channel_ids(mut self, channel_ids: Vec<Uuid>) -> Self {
        self.channel_ids = channel_ids;
        self
    }
}

/// Wrapper returned by `GET /api/v4/users/me/teams/:teamId/channels/categories`.
#[derive(Debug, Clone, Deserialize)]
pub struct ChannelCategoriesResponse {
    /// Category definitions.
    #[serde(default, deserialize_with = "null_or_default")]
    pub categories: Vec<ChannelCategory>,
    /// Preferred display order of category IDs.
    #[serde(default, deserialize_with = "null_or_default")]
    pub order: Vec<String>,
}

/// Partial sidebar channel category returned by batch
/// `PUT /api/v4/users/me/teams/:teamId/channels/categories`.
///
/// Unlike `GET .../categories` and single-category `PUT .../categories/:categoryId`, Infomaniak
/// kChat's batch update endpoint returns only `id`, `sorting` (often `null`), and `channel_ids`,
/// omitting `type`, `display_name`, `collapsed`, `muted`, `user_id`, and `team_id`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct BatchUpdatedCategory {
    /// Category identifier.
    pub id: String,
    /// Authoritative ordered channel UUIDs in this category.
    #[serde(default, deserialize_with = "null_or_default")]
    pub channel_ids: Vec<Uuid>,
    /// Optional sorting preference (`None` when kChat returns `"sorting": null` or omits it).
    #[serde(default)]
    pub sorting: Option<CategorySorting>,
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::{
        BatchUpdatedCategory, CategorySorting, ChannelCategory, CreateChannelCategoryRequest,
        UpdateChannelCategoryRequest,
    };

    #[test]
    fn category_sorting_serializes_and_deserializes_tolerantly() -> Result<(), serde_json::Error> {
        for (variant, raw, wire) in [
            (CategorySorting::Default, "", r#""""#),
            (CategorySorting::Manual, "manual", r#""manual""#),
            (CategorySorting::Alphabetical, "alpha", r#""alpha""#),
            (CategorySorting::Recent, "recent", r#""recent""#),
        ] {
            assert_eq!(variant.as_wire_str(), raw);
            assert_eq!(serde_json::to_string(&variant)?, wire);
            assert_eq!(serde_json::from_str::<CategorySorting>(wire)?, variant);
        }

        assert_eq!(
            serde_json::from_str::<CategorySorting>("null")?,
            CategorySorting::Default
        );
        assert_eq!(
            serde_json::from_str::<CategorySorting>(r#""future_mode""#)?,
            CategorySorting::Default
        );
        Ok(())
    }

    #[test]
    fn channel_category_to_update_request_preserves_fields_and_applies_overrides() {
        let (cat_user, cat_team) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let (default_user, default_team) = (Uuid::from_u128(10), Uuid::from_u128(20));
        let (ch_a, ch_b) = (Uuid::from_u128(100), Uuid::from_u128(101));

        let full = ChannelCategory {
            id: "cat-1".to_owned(),
            user_id: Some(cat_user),
            team_id: Some(cat_team),
            kind: "custom".to_owned(),
            display_name: "Ops".to_owned(),
            channel_ids: vec![ch_a, ch_b],
            muted: false,
            collapsed: true,
            sorting: CategorySorting::Recent,
        };
        assert_eq!(
            full.to_update_request(default_user, default_team, None, Some(true)),
            UpdateChannelCategoryRequest {
                id: "cat-1".to_owned(),
                user_id: cat_user,
                team_id: cat_team,
                kind: "custom".to_owned(),
                display_name: "Ops".to_owned(),
                collapsed: true,
                muted: true,
                sorting: CategorySorting::Recent,
                channel_ids: vec![ch_a, ch_b],
            }
        );

        let overridden = full
            .to_update_request(default_user, default_team, Some(false), None)
            .with_display_name("Platform")
            .with_sorting(CategorySorting::Alphabetical)
            .with_channel_ids(vec![ch_b]);
        assert_eq!(overridden.display_name, "Platform");
        assert_eq!(overridden.sorting, CategorySorting::Alphabetical);
        assert_eq!(overridden.channel_ids, vec![ch_b]);
        assert!(!overridden.collapsed);

        let without_ids = ChannelCategory {
            user_id: None,
            team_id: None,
            ..full
        };
        let fallback_req =
            without_ids.to_update_request(default_user, default_team, Some(false), None);
        assert_eq!(fallback_req.user_id, default_user);
        assert_eq!(fallback_req.team_id, default_team);
        assert_eq!(fallback_req.sorting, CategorySorting::Recent);
        assert!(!fallback_req.collapsed && !fallback_req.muted);
    }

    #[test]
    fn create_channel_category_request_skips_empty_channel_ids() -> Result<(), serde_json::Error> {
        let user_id = Uuid::from_u128(1);
        let team_id = Uuid::from_u128(2);
        let empty = CreateChannelCategoryRequest::custom(user_id, team_id, "Infra", Vec::new());
        let empty_json = serde_json::to_value(&empty)?;
        assert_eq!(empty_json["type"], "custom");
        assert_eq!(empty_json["display_name"], "Infra");
        assert!(empty_json.get("channel_ids").is_none());

        let ch_id = Uuid::from_u128(3);
        let with_ch = CreateChannelCategoryRequest::custom(user_id, team_id, "Infra", vec![ch_id]);
        let with_ch_json = serde_json::to_value(&with_ch)?;
        assert_eq!(with_ch_json["channel_ids"], serde_json::json!([ch_id]));
        Ok(())
    }

    #[test]
    fn batch_updated_category_deserializes_null_omitted_default_and_explicit_sorting()
    -> Result<(), serde_json::Error> {
        let ch_a = Uuid::from_u128(10);
        let null_sorting: BatchUpdatedCategory = serde_json::from_str(&format!(
            r#"{{"id":"cat-1","sorting":null,"channel_ids":["{ch_a}"]}}"#
        ))?;
        assert_eq!(
            null_sorting,
            BatchUpdatedCategory {
                id: "cat-1".to_owned(),
                channel_ids: vec![ch_a],
                sorting: None,
            }
        );

        let omitted_sorting: BatchUpdatedCategory =
            serde_json::from_str(r#"{"id":"cat-2","channel_ids":null}"#)?;
        assert_eq!(
            omitted_sorting,
            BatchUpdatedCategory {
                id: "cat-2".to_owned(),
                channel_ids: Vec::new(),
                sorting: None,
            }
        );

        let empty_sorting: BatchUpdatedCategory =
            serde_json::from_str(r#"{"id":"cat-3","sorting":"","channel_ids":[]}"#)?;
        assert_eq!(empty_sorting.sorting, Some(CategorySorting::Default));

        let alpha_sorting: BatchUpdatedCategory =
            serde_json::from_str(r#"{"id":"cat-4","sorting":"alpha","channel_ids":[]}"#)?;
        assert_eq!(alpha_sorting.sorting, Some(CategorySorting::Alphabetical));
        Ok(())
    }
}
