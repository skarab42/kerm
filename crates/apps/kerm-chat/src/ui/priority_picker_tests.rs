//! `TestBackend` rendering tests for the Priority Picker modal, composer priority chip
//! (standalone and with pending attachments), `NO_COLOR` fallback, and `/help` modal sync.

use kerm_chat_api::models::post::PostPriorityLevel;
use kerm_chat_core::{
    attachments::{AttachmentSource, PendingAttachment},
    messages::ComposerPriority,
};
use kerm_tui::ThemePreset;
use uuid::Uuid;

use crate::{
    i18n::TestLocaleGuard,
    state::{AppState, Overlay, PriorityPickerState},
    test_helpers::render_app_to_string,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn sample_state() -> AppState {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.active_channel_id = Some(Uuid::from_u128(100));
    state
}

#[test]
fn renders_priority_picker_modal_at_80x24_120x36_and_no_color() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let mut state = sample_state();
    let priority = ComposerPriority {
        level: PostPriorityLevel::Urgent,
        requested_ack: true,
        persistent_notifications: true,
    };
    state.open_overlay(Overlay::PriorityPicker(PriorityPickerState::open(priority)));

    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_app_to_string(&state, w, h)?;
        for expected in [
            "Message Priority",
            "Standard",
            "Important",
            "IMPORTANT",
            "Urgent",
            "URGENT",
            "[x] Request acknowledgement",
            "[x] Persistent notifications",
        ] {
            assert!(
                out.contains(expected),
                "missing {expected} at {w}x{h}:\n{out}"
            );
        }
        assert_eq!(state.layout.get().overlay_list.height, 5);
    }

    // NO_COLOR / monochrome fallback renders cleanly with the same badges.
    state.theme.monochrome = true;
    let mono = render_app_to_string(&state, 80, 24)?;
    assert!(mono.contains("IMPORTANT") && mono.contains("URGENT"));
    Ok(())
}

#[test]
fn renders_priority_picker_in_french_at_80x24() -> TestResult {
    let _locale = TestLocaleGuard::set("fr");
    let mut state = sample_state();
    state.open_overlay(Overlay::PriorityPicker(PriorityPickerState::open(
        ComposerPriority::default(),
    )));
    let out = render_app_to_string(&state, 80, 24)?;
    assert!(
        out.contains("Priorité du message"),
        "missing FR title:\n{out}"
    );
    assert!(
        out.contains("Demander un accusé de réception"),
        "missing FR ack option:\n{out}"
    );
    assert!(
        out.contains("Notifications persistantes"),
        "missing FR persistent option:\n{out}"
    );
    Ok(())
}

#[test]
fn renders_composer_priority_chip_standalone_and_with_attachments() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let mut state = sample_state();
    state.composer_priority = ComposerPriority {
        level: PostPriorityLevel::Urgent,
        requested_ack: true,
        persistent_notifications: true,
    };

    // Standalone chip at 80x24 and 120x36.
    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_app_to_string(&state, w, h)?;
        assert!(
            out.contains("URGENT"),
            "missing URGENT chip at {w}x{h}:\n{out}"
        );
        assert!(out.contains("Ack"), "missing Ack chip at {w}x{h}:\n{out}");
        assert!(
            out.contains("Persistent"),
            "missing Persistent chip at {w}x{h}:\n{out}"
        );
        assert!(
            out.contains("Alt+m"),
            "missing Alt+m hint at {w}x{h}:\n{out}"
        );
    }

    // Alongside pending attachments: both priority pill and filename are visible.
    state.pending_attachments.push(PendingAttachment {
        filename: "incident.log".to_owned(),
        size: 2048,
        source: AttachmentSource::Bytes(vec![0; 16]),
    });
    let with_attach = render_app_to_string(&state, 80, 24)?;
    assert!(
        with_attach.contains("URGENT") && with_attach.contains("incident.log"),
        "expected both URGENT prefix and attachment filename:\n{with_attach}"
    );

    // NO_COLOR fallback renders standalone and attachment chips cleanly.
    state.theme.monochrome = true;
    let mono = render_app_to_string(&state, 80, 24)?;
    assert!(mono.contains("URGENT") && mono.contains("incident.log"));
    Ok(())
}

#[test]
fn help_modal_includes_priority_and_ack_shortcuts_at_80x24() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let mut state = sample_state();
    state.open_overlay(Overlay::Help);
    let top = render_app_to_string(&state, 80, 24)?;
    state.help_scroll = 20;
    let bottom = render_app_to_string(&state, 80, 24)?;
    let combined = format!("{top}\n{bottom}");
    for expected in ["Alt+Shift+S/Alt+m", "/priority", "/a/A"] {
        assert!(
            combined.contains(expected),
            "missing {expected} in /help modal:\n{combined}"
        );
    }
    Ok(())
}
