//! UI-agnostic, locale-agnostic channel lifecycle helpers: slugification, field validation,
//! browse filtering, fuzzy ranking, and privacy helpers.

mod browse;
#[cfg(test)]
mod tests;
mod validation;

pub use self::{
    browse::{
        BrowseChannelFilter, BrowseChannelRow, channel_display_name, filter_browsed_channels,
        filtered_unjoined_public_channels, is_lifecycle_manageable_channel,
        toggled_channel_privacy,
    },
    validation::{
        CHANNEL_DISPLAY_NAME_MAX_LEN, CHANNEL_HEADER_MAX_LEN, CHANNEL_NAME_MAX_LEN,
        CHANNEL_NAME_MIN_LEN, CHANNEL_PURPOSE_MAX_LEN, ChannelEditField, ChannelValidationError,
        CreateChannelDraft, build_convert_gm_request, build_create_channel_request,
        build_patch_channel_request, slugify_channel_name, validate_channel_display_name,
        validate_channel_header, validate_channel_purpose, validate_channel_slug,
    },
};
