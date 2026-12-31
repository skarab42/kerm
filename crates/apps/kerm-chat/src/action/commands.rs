//! Local IRC slash-command execution and workspace/channel command handlers.

use kerm_chat_core::{
    channel_info::ChannelInfoTab,
    channel_lifecycle::{BrowseChannelFilter, ChannelEditField as EditField},
};
use rust_i18n::t;

use super::{
    Effect, PostEffect, SessionEffect,
    attach::cmd_attach,
    browse_channels::{open_browse_channels, open_browse_channels_with},
    category_crud::{cmd_category_create, cmd_category_delete, cmd_category_rename},
    category_manage::{cmd_category_move, cmd_fav},
    category_ops::{cmd_category_read, cmd_category_sort, cmd_unreads},
    channel_info::open_channel_info_modal,
    channel_manage::{cmd_archive, cmd_channel, cmd_edit_channel_field, cmd_privacy},
    composer_submit::{ComposerTarget, send_chat_message},
    dm::cmd_msg,
    dm_visibility::cmd_close,
    drafts::sync_thread_draft,
    drafts_view::cmd_drafts,
    keymap_cmd::cmd_keymap,
    meet::cmd_meet,
    mute::cmd_mute,
    notify::cmd_notify,
    params::SetCollapsePreviewsParams,
    post_actions::toggle_pin_selected_post,
    priority::cmd_priority,
    reminders_modal::open_reminders_modal,
    schedule_modal::cmd_schedule,
    search::{open_mentions_modal, open_saved_modal, open_search_modal},
    status_cmd::{cmd_mouse, cmd_status, cmd_theme},
    threads_view::cmd_threads,
    update::cmd_update,
    workspace::{open_channel_by_id, switch_to_workspace},
};
use crate::{
    command::{DomainSlashCommand, SlashCommand},
    state::{AppState, FocusPane, Overlay, WorkspacePickerState},
};

pub(super) fn execute_slash_command(
    state: &mut AppState,
    target: ComposerTarget,
    cmd: SlashCommand,
) -> Vec<Effect> {
    match cmd {
        SlashCommand::Theme(arg) => cmd_theme(state, arg.as_deref()),
        SlashCommand::Keymap(arg) => cmd_keymap(state, arg.as_deref()),
        SlashCommand::Mouse(arg) => cmd_mouse(state, arg.as_deref()),
        SlashCommand::Domain(domain) => execute_domain_command(state, target, domain),
    }
}

fn execute_domain_command(
    state: &mut AppState,
    target: ComposerTarget,
    cmd: DomainSlashCommand,
) -> Vec<Effect> {
    use DomainSlashCommand as Cmd;
    match cmd {
        Cmd::Join(arg) => cmd_join(state, target, arg),
        Cmd::Browse => open_browse_channels(state),
        Cmd::Channel(c) => cmd_channel(state, target, c),
        Cmd::Info => cmd_channel_info(state, target, ChannelInfoTab::Info),
        Cmd::Members => cmd_channel_info(state, target, ChannelInfoTab::Members),
        Cmd::Rename(arg) => cmd_edit_channel_field(state, target, EditField::DisplayName, arg),
        Cmd::Header(arg) => cmd_edit_channel_field(state, target, EditField::Header, arg),
        Cmd::Purpose(arg) => cmd_edit_channel_field(state, target, EditField::Purpose, arg),
        Cmd::Archive => cmd_archive(state, target),
        Cmd::Unarchive(q) => open_browse_channels_with(state, BrowseChannelFilter::Archived, q),
        Cmd::Privacy => cmd_privacy(state, target),
        Cmd::Msg { target: who, text } => cmd_msg(state, who.as_deref(), text),
        Cmd::Close => cmd_close(state, target),
        Cmd::Meet(arg) => cmd_meet(state, target, arg.as_deref()),
        Cmd::Me(arg) => cmd_me(state, target, arg),
        Cmd::Mute(arg) => cmd_mute(state, target, arg, true),
        Cmd::Unmute(arg) => cmd_mute(state, target, arg, false),
        Cmd::Favorite(arg) => cmd_fav(state, target, arg),
        Cmd::Category(c) => cmd_category(state, &c),
        Cmd::Unreads(arg) => cmd_unreads(state, arg),
        Cmd::Search(arg) => open_search_modal(state, arg),
        Cmd::Mentions => open_mentions_modal(state),
        Cmd::Saved => open_saved_modal(state),
        Cmd::Pin => cmd_pin(state, target),
        Cmd::Pins => cmd_pins(state, target),
        Cmd::Reminders => open_reminders_modal(state),
        Cmd::Threads(arg) => cmd_threads(state, arg.as_deref()),
        Cmd::Drafts(arg) => cmd_drafts(state, arg.as_deref()),
        Cmd::Schedule(arg) => cmd_schedule(state, target, arg.as_deref()),
        Cmd::Priority(arg) => cmd_priority(state, target, arg.as_deref()),
        Cmd::Attach(arg) => cmd_attach(state, target, arg),
        Cmd::Workspace(arg) => cmd_workspace(state, arg),
        Cmd::Notify(arg) => cmd_notify(state, arg.as_deref()),
        Cmd::Update(arg) => cmd_update(state, arg.as_deref()),
        Cmd::Status(arg) => cmd_status(state, arg.as_deref()),
        Cmd::Collapse => cmd_collapse_previews(state, true),
        Cmd::Expand => cmd_collapse_previews(state, false),
        Cmd::Clear => cmd_clear(state),
        Cmd::Help => cmd_help(state),
        Cmd::Logout => cmd_logout(state),
        Cmd::Quit => cmd_quit(state),
    }
}

fn cmd_channel_info(
    state: &mut AppState,
    target: ComposerTarget,
    tab: ChannelInfoTab,
) -> Vec<Effect> {
    open_channel_info_modal(state, target.channel_id(state), tab)
}

fn cmd_pin(state: &mut AppState, target: ComposerTarget) -> Vec<Effect> {
    toggle_pin_selected_post(state, matches!(target, ComposerTarget::Thread { .. }), true)
}

fn cmd_help(state: &mut AppState) -> Vec<Effect> {
    state.open_overlay(Overlay::Help);
    Vec::new()
}

fn cmd_logout(state: &AppState) -> Vec<Effect> {
    vec![Effect::Session(SessionEffect::Logout {
        generation: state.workspace_generation,
    })]
}

fn cmd_quit(state: &mut AppState) -> Vec<Effect> {
    state.should_quit = true;
    sync_thread_draft(state)
}

fn cmd_category(
    state: &mut AppState,
    cmd: &kerm_chat_core::command::CategoryCommand,
) -> Vec<Effect> {
    use kerm_chat_core::command::CategoryCommand;
    match cmd {
        CategoryCommand::Create { name } => cmd_category_create(state, name),
        CategoryCommand::Rename { target, new_name } => {
            cmd_category_rename(state, target, new_name)
        }
        CategoryCommand::Delete { target } => cmd_category_delete(state, target),
        CategoryCommand::Move { channel, category } => cmd_category_move(state, channel, category),
        CategoryCommand::Sort { target, sorting } => cmd_category_sort(state, target, *sorting),
        CategoryCommand::Read { target } => cmd_category_read(state, target.as_deref()),
        CategoryCommand::Usage => {
            state.set_error(t!("cmd.category_usage").into_owned());
            Vec::new()
        }
    }
}

fn cmd_pins(state: &mut AppState, target: ComposerTarget) -> Vec<Effect> {
    let explicit_channel = match target {
        ComposerTarget::Thread { channel_id, .. } => Some(channel_id),
        ComposerTarget::Channel => None,
    };
    super::pinned_modal::open_pinned_modal(state, explicit_channel)
}

fn cmd_clear(state: &mut AppState) -> Vec<Effect> {
    let effects = sync_thread_draft(state);
    state.reset_active_channel_state();
    state.set_info(t!("cmd.cleared").into_owned());
    effects
}

fn cmd_collapse_previews(state: &mut AppState, collapsed: bool) -> Vec<Effect> {
    let previous = state.media_collapse.default_collapsed();
    state.media_collapse.apply_global_command(collapsed);
    state.invalidate_streams();
    let msg_key = if collapsed {
        "cmd.previews_collapsed"
    } else {
        "cmd.previews_expanded"
    };
    state.set_info(t!(msg_key).into_owned());
    let mut effects = if collapsed {
        Vec::new()
    } else {
        super::media::schedule_inline_image_loads(state)
    };
    if let (Some(server), Some(me)) = (state.active_server(), state.me.as_ref()) {
        effects.push(Effect::Post(PostEffect::SetCollapsePreviews(
            SetCollapsePreviewsParams {
                generation: state.workspace_generation,
                subdomain: server.name.clone(),
                user_id: me.id,
                collapsed,
                previous,
            },
        )));
    }
    effects
}

pub(super) fn apply_collapse_previews_update_failed(
    state: &mut AppState,
    generation: u64,
    previous: bool,
    message: String,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    state.media_collapse.set_default_collapsed(previous);
    state.invalidate_streams();
    state.set_error(message);
    if previous {
        Vec::new()
    } else {
        super::media::schedule_inline_image_loads(state)
    }
}

fn cmd_join(state: &mut AppState, target: ComposerTarget, arg: Option<String>) -> Vec<Effect> {
    let Some(query) = arg else {
        return err_empty(state, t!("cmd.join_usage").into_owned());
    };
    if let Some(channel_id) = state.find_channel_by_query(&query) {
        state.focus = FocusPane::Composer;
        state.sync_composer_focus();
        return open_channel_by_id(state, channel_id);
    }
    let command_target = target.command_target(state);
    if command_target.is_none() || state.active_server().is_none() {
        return err_empty(
            state,
            t!("cmd.join_not_found", query = query.as_str()).into_owned(),
        );
    }
    let raw = format!("/join {query}");
    super::server_cmd::handle_unknown_command(state, command_target, &raw, "/join".to_owned())
}

fn cmd_me(state: &mut AppState, target: ComposerTarget, arg: Option<String>) -> Vec<Effect> {
    let Some(action) = arg else {
        return err_empty(state, t!("cmd.me_usage").into_owned());
    };
    let body = format!("_{action}_");
    match target {
        ComposerTarget::Channel => send_chat_message(state, body, false),
        ComposerTarget::Thread {
            channel_id,
            root_post_id,
        } => {
            let snapshot = body.clone();
            super::thread_composer::send_thread_reply(
                state,
                (channel_id, root_post_id),
                body,
                snapshot,
                false,
            )
        }
    }
}

fn err_empty(state: &mut AppState, msg: String) -> Vec<Effect> {
    state.set_error(msg);
    Vec::new()
}

fn cmd_workspace(state: &mut AppState, arg: Option<String>) -> Vec<Effect> {
    let Some(query) = arg else {
        if state.servers.is_empty() {
            return Vec::new();
        }
        let selected = state
            .active_server_idx
            .min(state.servers.len().saturating_sub(1));
        state.open_overlay(Overlay::WorkspacePicker(WorkspacePickerState { selected }));
        return Vec::new();
    };

    let Some(target) = state.find_server_by_query(&query) else {
        state.set_error(t!("cmd.ws_not_found", query = query.as_str()).into_owned());
        return Vec::new();
    };
    let subdomain = target.name.clone();
    let display_name = target.display_name.clone();
    switch_to_workspace(state, subdomain, &display_name)
}
