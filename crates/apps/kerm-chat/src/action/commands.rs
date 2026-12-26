//! Local IRC slash-command execution and workspace/channel command handlers.

use rust_i18n::t;

use super::{
    Effect, SessionEffect,
    attach::cmd_attach,
    category_crud::{cmd_category_create, cmd_category_delete, cmd_category_rename},
    category_manage::{cmd_category_move, cmd_fav},
    category_ops::{cmd_category_read, cmd_category_sort, cmd_unreads},
    channel_manage::{cmd_archive, cmd_channel, cmd_edit_channel_field, cmd_privacy},
    composer_submit::{ComposerTarget, send_chat_message},
    dm::cmd_msg,
    dm_visibility::cmd_close,
    drafts::sync_thread_draft,
    keymap_cmd::cmd_keymap,
    meet::cmd_meet,
    mute::cmd_mute,
    notify::cmd_notify,
    post_actions::toggle_pin_selected_post,
    search::{open_mentions_modal, open_saved_modal, open_search_modal},
    status_cmd::{cmd_mouse, cmd_status, cmd_theme},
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
    match cmd {
        DomainSlashCommand::Join(arg) => cmd_join(state, target, arg),
        DomainSlashCommand::Browse => super::browse_channels::open_browse_channels(state),
        DomainSlashCommand::Channel(cmd) => cmd_channel(state, target, cmd),
        DomainSlashCommand::Info => super::channel_info::open_channel_info_modal(
            state,
            target.channel_id(state),
            kerm_chat_core::channel_info::ChannelInfoTab::Info,
        ),
        DomainSlashCommand::Members => super::channel_info::open_channel_info_modal(
            state,
            target.channel_id(state),
            kerm_chat_core::channel_info::ChannelInfoTab::Members,
        ),
        DomainSlashCommand::Rename(arg) => cmd_edit_channel_field(
            state,
            target,
            kerm_chat_core::channel_lifecycle::ChannelEditField::DisplayName,
            arg,
        ),
        DomainSlashCommand::Header(arg) => cmd_edit_channel_field(
            state,
            target,
            kerm_chat_core::channel_lifecycle::ChannelEditField::Header,
            arg,
        ),
        DomainSlashCommand::Purpose(arg) => cmd_edit_channel_field(
            state,
            target,
            kerm_chat_core::channel_lifecycle::ChannelEditField::Purpose,
            arg,
        ),
        DomainSlashCommand::Archive => cmd_archive(state, target),
        DomainSlashCommand::Unarchive(query) => super::browse_channels::open_browse_channels_with(
            state,
            kerm_chat_core::channel_lifecycle::BrowseChannelFilter::Archived,
            query,
        ),
        DomainSlashCommand::Privacy => cmd_privacy(state, target),
        DomainSlashCommand::Msg { target: who, text } => cmd_msg(state, who.as_deref(), text),
        DomainSlashCommand::Close => cmd_close(state, target),
        DomainSlashCommand::Meet(arg) => cmd_meet(state, target, arg.as_deref()),
        DomainSlashCommand::Me(arg) => cmd_me(state, target, arg),
        DomainSlashCommand::Mute(arg) => cmd_mute(state, target, arg, true),
        DomainSlashCommand::Unmute(arg) => cmd_mute(state, target, arg, false),
        DomainSlashCommand::Favorite(arg) => cmd_fav(state, target, arg),
        DomainSlashCommand::Category(cmd) => cmd_category(state, &cmd),
        DomainSlashCommand::Unreads(arg) => cmd_unreads(state, arg),
        other => execute_secondary_domain_command(state, target, other),
    }
}

fn execute_secondary_domain_command(
    state: &mut AppState,
    target: ComposerTarget,
    cmd: DomainSlashCommand,
) -> Vec<Effect> {
    match cmd {
        DomainSlashCommand::Search(arg) => open_search_modal(state, arg),
        DomainSlashCommand::Mentions => open_mentions_modal(state),
        DomainSlashCommand::Saved => open_saved_modal(state),
        DomainSlashCommand::Pin => {
            toggle_pin_selected_post(state, matches!(target, ComposerTarget::Thread { .. }), true)
        }
        DomainSlashCommand::Pins => cmd_pins(state, target),
        DomainSlashCommand::Reminders => super::reminders_modal::open_reminders_modal(state),
        DomainSlashCommand::Threads(arg) => super::threads_view::cmd_threads(state, arg.as_deref()),
        DomainSlashCommand::Drafts(arg) => super::drafts_view::cmd_drafts(state, arg.as_deref()),
        DomainSlashCommand::Schedule(arg) => {
            super::schedule_modal::cmd_schedule(state, target, arg.as_deref())
        }
        DomainSlashCommand::Priority(arg) => {
            super::priority::cmd_priority(state, target, arg.as_deref())
        }
        DomainSlashCommand::Attach(arg) => cmd_attach(state, target, arg),
        DomainSlashCommand::Workspace(arg) => cmd_workspace(state, arg),
        DomainSlashCommand::Notify(arg) => cmd_notify(state, arg.as_deref()),
        DomainSlashCommand::Update(arg) => super::update::cmd_update(state, arg.as_deref()),
        DomainSlashCommand::Status(arg) => cmd_status(state, arg.as_deref()),
        DomainSlashCommand::Clear => cmd_clear(state),
        DomainSlashCommand::Help => {
            state.open_overlay(Overlay::Help);
            Vec::new()
        }
        DomainSlashCommand::Logout => vec![Effect::Session(SessionEffect::Logout {
            generation: state.workspace_generation,
        })],
        DomainSlashCommand::Quit => {
            state.should_quit = true;
            sync_thread_draft(state)
        }
        _ => Vec::new(),
    }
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
