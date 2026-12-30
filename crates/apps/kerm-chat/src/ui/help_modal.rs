//! Scrollable `/help` modal rendering keybindings and slash commands for `kerm-chat`.

mod commands;
mod keys;
#[cfg(test)]
mod tests;

use kerm_tui::{HelpModalLabels, HelpSection, Keymap};
use ratatui::{Frame, layout::Rect};
use rust_i18n::t;

use self::{commands::help_command_rows, keys::keybinding_sections};
use crate::{state::AppState, ui::help_bar::pair_key};

type KeyGroup<A> = (&'static [A], &'static str);

#[derive(Default)]
struct RowBuilder {
    rows: Vec<(String, String)>,
}

impl RowBuilder {
    fn groups<A: Copy + Eq + Ord + std::hash::Hash + std::fmt::Debug>(
        &mut self,
        keymap: &Keymap<A>,
        sep: &str,
        groups: &[KeyGroup<A>],
    ) {
        for &(actions, suffix) in groups {
            let parts: Vec<Option<String>> =
                actions.iter().map(|&a| keymap.primary_key(a)).collect();
            self.sep(&parts, sep, suffix);
        }
    }

    fn pair<A: Copy + Eq + Ord + std::hash::Hash + std::fmt::Debug>(
        &mut self,
        keymap: &Keymap<A>,
        pair: (A, A),
        suffix: &str,
    ) {
        self.push(
            pair_key(keymap.primary_key(pair.0), keymap.primary_key(pair.1)),
            suffix,
        );
    }

    fn sep(&mut self, parts: &[Option<String>], sep: &str, suffix: &str) {
        self.push(join_sep(parts, sep), suffix);
    }

    fn push(&mut self, key: Option<String>, suffix: &str) {
        if let Some(left) = key {
            let i18n_key = format!("help_modal.{suffix}");
            self.rows.push((left, t!(&i18n_key).into_owned()));
        }
    }
}

fn join_sep(parts: &[Option<String>], sep: &str) -> Option<String> {
    let joined: Vec<&str> = parts.iter().flatten().map(String::as_str).collect();
    (!joined.is_empty()).then(|| joined.join(sep))
}

/// Renders the centered `/help` modal with dynamic keymap bindings and slash commands.
pub(super) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let headings = [
        t!("help_modal.section_global"),
        t!("help_modal.section_sidebar"),
        t!("help_modal.section_messages"),
        t!("help_modal.section_composer"),
        t!("help_modal.section_views"),
        t!("help_modal.commands_section"),
    ];
    let [global, sidebar, messages, composer, views] = keybinding_sections(&state.keymap);
    let row_sets = [
        global,
        sidebar,
        messages,
        composer,
        views,
        help_command_rows(),
    ];
    let sections: Vec<HelpSection<'_>> = headings
        .iter()
        .zip(row_sets)
        .filter(|(_, rows)| !rows.is_empty())
        .map(|(heading, rows)| HelpSection { heading, rows })
        .collect();

    let (title, scroll, close) = (
        t!("help_modal.title"),
        t!("help.scroll"),
        t!("help_modal.close"),
    );
    let labels = HelpModalLabels {
        title: &title,
        scroll: &scroll,
        close: &close,
    };
    let layout = kerm_tui::render_help_modal(
        frame,
        area,
        (&sections, state.help_scroll),
        &labels,
        (&state.theme, &state.keymap.common),
    );
    let mut regions = state.layout.get();
    regions.overlay_modal = layout.modal;
    regions.overlay_max_scroll = layout.max_scroll;
    regions.modal_cancel_btn = layout.cancel_btn.unwrap_or_default();
    state.layout.set(regions);
}
