//! Deterministic `TestBackend` rendering tests for the `Overlay::BroadcastConfirm` modal.

use kerm_chat_api::models::channel::ChannelType;
use kerm_chat_core::BroadcastMention;
use kerm_tui::Theme;
use ratatui::{Terminal, backend::TestBackend, style::Color};
use uuid::Uuid;

use crate::{
    state::{BroadcastConfirmState, BroadcastSendTarget, Overlay},
    test_helpers::{ready_general_state, render_app_to_string},
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn sample_confirm(channel_kind: ChannelType, channel_name: &str) -> BroadcastConfirmState {
    BroadcastConfirmState {
        target: BroadcastSendTarget::Channel {
            channel_id: Uuid::from_u128(1),
        },
        channel_name: channel_name.to_owned(),
        channel_kind,
        member_count: 42,
        raw_trimmed: "Heads up @channel @here".to_owned(),
        message: "Heads up @channel @here".to_owned(),
        mentions: vec![BroadcastMention::Channel, BroadcastMention::Here],
    }
}

#[test]
fn broadcast_confirm_renders_at_80x24_and_120x36_for_public_and_private_channels() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _) = ready_general_state();

    for (kind, name, expected_tokens) in [
        (ChannelType::Public, "general", vec!["#general"]),
        (ChannelType::Private, "ops", vec!["🔒", "ops"]),
    ] {
        state.overlay = Overlay::BroadcastConfirm(Box::new(sample_confirm(kind, name)));
        for (w, h) in [(80, 24), (120, 36)] {
            let out = render_app_to_string(&state, w, h)?;
            assert!(
                out.contains("Confirm notification"),
                "missing title at {w}x{h}:\n{out}"
            );
            assert!(
                out.contains("@channel, @here"),
                "missing mentions at {w}x{h}:\n{out}"
            );
            assert!(
                out.contains("~42"),
                "missing member count at {w}x{h}:\n{out}"
            );
            for token in &expected_tokens {
                assert!(
                    out.contains(token),
                    "missing channel token `{token}` at {w}x{h}:\n{out}"
                );
            }
            assert!(
                out.contains("[Esc] Cancel") && out.contains("[↵] Send"),
                "missing footer actions at {w}x{h}:\n{out}"
            );
            let regions = state.layout.get();
            assert!(regions.overlay_modal.width > 0);
            assert!(regions.modal_cancel_btn.width > 0);
            assert!(regions.modal_confirm_btn.width > 0);
        }
    }
    Ok(())
}

#[test]
fn broadcast_confirm_renders_cleanly_in_no_color_and_french() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("fr");
    let (mut state, _) = ready_general_state();
    state.theme = Theme::monochrome();
    state.overlay =
        Overlay::BroadcastConfirm(Box::new(sample_confirm(ChannelType::Public, "general")));

    let backend = TestBackend::new(80, 24);
    let mut terminal = Terminal::new(backend)?;
    terminal.draw(|frame| crate::ui::draw(frame, &state))?;
    let buf = terminal.backend().buffer();
    let modal = state.layout.get().overlay_modal;
    assert!(modal.width > 0 && modal.height > 0);
    for y in modal.y..modal.y.saturating_add(modal.height) {
        for x in modal.x..modal.x.saturating_add(modal.width) {
            let cell = &buf[(x, y)];
            assert!(
                matches!(cell.fg, Color::Reset),
                "expected Reset fg inside modal under NO_COLOR at ({x},{y}), got {:?}",
                cell.fg
            );
            assert!(
                matches!(cell.bg, Color::Reset),
                "expected Reset bg inside modal under NO_COLOR at ({x},{y}), got {:?}",
                cell.bg
            );
        }
    }

    let out = render_app_to_string(&state, 80, 24)?;
    assert!(
        out.contains("Confirmer la notification"),
        "missing FR title:\n{out}"
    );
    assert!(out.contains("Envoyer"), "missing FR confirm label:\n{out}");
    Ok(())
}

fn buffer_slice(buf: &ratatui::buffer::Buffer, rect: ratatui::layout::Rect) -> String {
    (rect.x..rect.right())
        .map(|x| buf[(x, rect.y)].symbol())
        .collect()
}

#[test]
fn confirm_footer_resolves_custom_keymap_and_unbinding_in_en_and_fr() -> TestResult {
    let custom_file = kerm_tui::KeymapFile::parse_toml(
        "[common.global]\ndismiss = [\"Ctrl+G\"]\n\
         [common.nav]\nconfirm = [\"Ctrl+Y\"]\ncancel = []\n",
    );
    let unbound_file = kerm_tui::KeymapFile::parse_toml(
        "[common.global]\ndismiss = []\n\
         [common.nav]\nconfirm = []\ncancel = []\n",
    );

    for (locale, cancel_lbl, confirm_lbl) in
        [("en", "Cancel", "Send"), ("fr", "Annuler", "Envoyer")]
    {
        let _guard = crate::i18n::TestLocaleGuard::set(locale);
        let (mut state, _) = ready_general_state();
        state.overlay =
            Overlay::BroadcastConfirm(Box::new(sample_confirm(ChannelType::Public, "general")));
        state.keymap =
            crate::keymap::ChatKeymap::load(kerm_tui::KeymapPreset::Default, &custom_file);

        let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
        terminal.draw(|frame| crate::ui::draw(frame, &state))?;
        let regions = state.layout.get();
        let buf = terminal.backend().buffer();
        assert_eq!(
            buffer_slice(buf, regions.modal_cancel_btn),
            format!("[Ctrl+G] {cancel_lbl}")
        );
        assert_eq!(
            buffer_slice(buf, regions.modal_confirm_btn),
            format!("[Ctrl+Y] {confirm_lbl}")
        );

        state.keymap =
            crate::keymap::ChatKeymap::load(kerm_tui::KeymapPreset::Default, &unbound_file);
        terminal.draw(|frame| crate::ui::draw(frame, &state))?;
        let regions = state.layout.get();
        let buf = terminal.backend().buffer();
        assert_eq!(buffer_slice(buf, regions.modal_cancel_btn), cancel_lbl);
        assert_eq!(buffer_slice(buf, regions.modal_confirm_btn), confirm_lbl);
    }
    Ok(())
}
