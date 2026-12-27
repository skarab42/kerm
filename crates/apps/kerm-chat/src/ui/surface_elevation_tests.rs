//! Deterministic `TestBackend` tests for tonal surface elevation, frameless modals/inputs,
//! transparent fallback, and `NO_COLOR` monochrome rendering in `kerm-chat`.

use kerm_chat_api::models::{channel::Channel, post::Post};
use kerm_chat_core::channel_info::ChannelInfoTab;
use kerm_tui::{Theme, ThemePreset};
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer, layout::Rect, style::Color};
use uuid::Uuid;

use super::draw;
use crate::state::{
    AppState, ChannelInfoModalState, LoadStatus, OnboardingState, Overlay, QuickSwitcherState,
    RemindPickerFocus, RemindPickerState, ScheduleModalFocus, ScheduleModalMode,
    ScheduleModalState, ScheduleSource, Screen, SearchModalState,
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn draw_buffer(state: &AppState, width: u16, height: u16) -> TestResult<Buffer> {
    let mut terminal = Terminal::new(TestBackend::new(width, height))?;
    terminal.draw(|frame| draw(frame, state))?;
    Ok(terminal.backend().buffer().clone())
}

fn ready_chat_state(theme: Theme) -> TestResult<AppState> {
    let mut state = AppState::new(ThemePreset::Charm);
    state.theme = theme;
    state.sync_composer_placeholder();
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"General","name":"general"}"#,
    )?;
    let ch_id = ch.id;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    let post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(1),
        "channel_id": ch_id,
        "user_id": Uuid::from_u128(99),
        "message": "Hello tonal surfaces!",
        "create_at": 1_765_026_000_000_u64,
    }))?;
    state.stream.buffer.posts = vec![post];
    state.stream.posts_revision = 2;
    Ok(state)
}

fn assert_no_reset_bg_holes(buf: &Buffer, rect: Rect, label: &str) {
    for y in rect.y..rect.bottom() {
        for x in rect.x..rect.right() {
            assert_ne!(
                buf[(x, y)].bg,
                Color::Reset,
                "{label} has Color::Reset hole at ({x}, {y}) symbol={:?}",
                buf[(x, y)].symbol()
            );
        }
    }
}

#[test]
fn main_workspace_and_quick_switcher_paint_tonal_surfaces_at_80x24() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let theme = Theme::from_preset(ThemePreset::Charm);
    let base_bg = theme
        .surface_base
        .unwrap_or_else(|| unreachable!("Charm defines surface_base"));
    let panel_bg = theme
        .surface_panel
        .unwrap_or_else(|| unreachable!("Charm defines surface_panel"));
    let input_bg = theme
        .surface_input
        .unwrap_or_else(|| unreachable!("Charm defines surface_input"));
    let elevated_bg = theme
        .surface_elevated
        .unwrap_or_else(|| unreachable!("Charm defines surface_elevated"));

    let mut state = ready_chat_state(theme)?;
    let buf = draw_buffer(&state, 80, 24)?;
    let regions = state.layout.get();

    // Channel header + message stream have zero Color::Reset holes and paint surface_base.
    assert_no_reset_bg_holes(&buf, regions.messages, "header+stream");
    assert_eq!(buf[(regions.messages.x, regions.messages.y)].bg, base_bg);
    assert_eq!(
        buf[(regions.messages.x, regions.messages.y + 2)].bg,
        base_bg
    );

    // Sidebar and unified footer block (rows 21..=23 at 80x24) paint surface_panel.
    assert_eq!(buf[(regions.sidebar.x, regions.sidebar.y + 3)].bg, panel_bg);
    for footer_y in 21..=23 {
        assert_eq!(buf[(0, footer_y)].bg, panel_bg);
    }
    // Breathing row above footer (row 20), unfocused header rules, and composer rule omit `─`/`━`.
    assert_eq!(buf[(0, 20)].symbol(), " ");
    assert_eq!(buf[(0, 20)].bg, base_bg);
    assert_eq!(
        buf[(regions.messages.x, regions.messages.y + 1)].symbol(),
        " "
    );
    assert_eq!(
        buf[(regions.composer.x, regions.composer.y.saturating_sub(1))].symbol(),
        " "
    );

    // Composer paints surface_input with focused left accent bar.
    assert_eq!(buf[(regions.composer.x, regions.composer.y)].bg, input_bg);
    assert_eq!(buf[(regions.composer.x, regions.composer.y)].symbol(), "┃");

    // Quick Switcher paints surface_elevated + `┃`, 1-row top padding, and surface_input filter.
    assert_quick_switcher_surfaces(&mut state, input_bg, elevated_bg)?;
    Ok(())
}

fn assert_quick_switcher_surfaces(
    state: &mut AppState,
    input_bg: Color,
    elevated_bg: Color,
) -> TestResult {
    state.overlay = Overlay::QuickSwitcher(QuickSwitcherState {
        query: "gen".to_owned(),
        ..QuickSwitcherState::default()
    });
    let sw_buf = draw_buffer(state, 80, 24)?;
    let modal = state.layout.get().overlay_modal;
    assert!(modal.width > 0 && modal.height > 0);
    for y in modal.y..modal.bottom() {
        assert_eq!(sw_buf[(modal.x, y)].symbol(), "┃");
        assert_eq!(sw_buf[(modal.x, y)].bg, elevated_bg);
    }
    let filter_x = modal.x + 3;
    // Row modal.y is blank top breathing room on surface_elevated; title is at modal.y + 1.
    assert_eq!(
        (
            sw_buf[(filter_x, modal.y)].symbol(),
            sw_buf[(filter_x, modal.y)].bg
        ),
        (" ", elevated_bg)
    );
    let filter_y = modal.y + 3;
    assert_eq!(
        (
            sw_buf[(filter_x, filter_y)].symbol(),
            sw_buf[(filter_x, filter_y)].bg
        ),
        ("┃", input_bg)
    );
    assert_eq!(
        (
            sw_buf[(filter_x + 2, filter_y)].symbol(),
            sw_buf[(filter_x + 2, filter_y)].bg
        ),
        ("❯", input_bg)
    );
    // Row directly below filter input is clean surface_elevated breathing space (no `─` rule).
    assert_eq!(
        (
            sw_buf[(filter_x, filter_y + 1)].symbol(),
            sw_buf[(filter_x, filter_y + 1)].bg
        ),
        (" ", elevated_bg)
    );
    Ok(())
}

fn charm_ready_state_with_input_bg() -> TestResult<(AppState, Color)> {
    let theme = Theme::from_preset(ThemePreset::Charm);
    let input_bg = theme
        .surface_input
        .unwrap_or_else(|| unreachable!("Charm defines surface_input"));
    Ok((ready_chat_state(theme)?, input_bg))
}

#[test]
fn search_schedule_and_remind_modal_inputs_paint_surface_input_and_accent_bar() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, input_bg) = charm_ready_state_with_input_bg()?;

    // Search modal input row: top_pad (0) + title (1) + pad (2) + tabs (3) + spacer (4) + input (5).
    state.overlay = Overlay::Search(Box::new(SearchModalState::open_search(
        "hello",
        &state.theme,
    )));
    let search_buf = draw_buffer(&state, 80, 24)?;
    let search_modal = state.layout.get().overlay_modal;
    let search_input_x = search_modal.x + 3;
    let search_spacer_y = search_modal.y + 4;
    let search_input_y = search_modal.y + 5;
    assert_eq!(search_buf[(search_input_x, search_spacer_y)].symbol(), " ");
    assert_eq!(search_buf[(search_input_x, search_input_y)].symbol(), "┃");
    assert_eq!(search_buf[(search_input_x, search_input_y)].bg, input_bg);
    assert_eq!(
        search_buf[(search_input_x, search_input_y + 1)].symbol(),
        " "
    );

    // Schedule modal custom input row (unfocused -> `▎`, focused -> `┃`).
    let mut sched = ScheduleModalState::open_create(ScheduleModalMode::Create {
        channel_id: Uuid::from_u128(1),
        root_id: None,
        message: "Ping".to_owned(),
        attachments: Vec::new(),
        priority: None,
        source: ScheduleSource::ChannelComposer,
    });
    sched.focus = ScheduleModalFocus::Presets;
    state.overlay = Overlay::ScheduleModal(Box::new(sched));
    let sched_buf = draw_buffer(&state, 80, 24)?;
    let sched_modal = state.layout.get().overlay_modal;
    let sched_input_row = (sched_modal.y..sched_modal.bottom())
        .find(|&y| sched_buf[(sched_modal.x + 3, y)].bg == input_bg);
    assert!(sched_input_row.is_some(), "expected schedule input surface");
    if let Some(y) = sched_input_row {
        assert_eq!(sched_buf[(sched_modal.x + 3, y)].symbol(), "▎");
    }

    // RemindPicker custom input row when focused -> `┃`.
    let mut remind =
        RemindPickerState::open(Uuid::from_u128(1), "Preview".to_owned(), true, &state.theme);
    remind.focus = RemindPickerFocus::Custom;
    state.overlay = Overlay::RemindPicker(Box::new(remind));
    let remind_buf = draw_buffer(&state, 80, 24)?;
    let remind_modal = state.layout.get().overlay_modal;
    let remind_input_row = (remind_modal.y..remind_modal.bottom())
        .find(|&y| remind_buf[(remind_modal.x + 3, y)].bg == input_bg);
    assert!(remind_input_row.is_some(), "expected remind input surface");
    if let Some(y) = remind_input_row {
        assert_eq!(remind_buf[(remind_modal.x + 3, y)].symbol(), "┃");
    }
    Ok(())
}

#[test]
fn channel_info_members_filter_bar_paints_surface_input_and_focus_bar_at_80x24() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, input_bg) = charm_ready_state_with_input_bg()?;
    let ch_id = state.channels[0].id;

    for (focused, expected_bar) in [(false, "▎"), (true, "┃")] {
        let mut modal = ChannelInfoModalState::open(ch_id, ChannelInfoTab::Members);
        modal.loading = false;
        modal.filter_focused = focused;
        state.overlay = Overlay::ChannelInfo(Box::new(modal));

        let buf = draw_buffer(&state, 80, 24)?;
        let filter = state.layout.get().channel_info_filter;
        assert!(filter.width > 4 && filter.height == 1);
        for x in filter.x..filter.right() {
            assert_eq!(buf[(x, filter.y)].bg, input_bg);
        }
        assert_eq!(buf[(filter.x, filter.y)].symbol(), expected_bar);
        assert_eq!(buf[(filter.x + 2, filter.y)].symbol(), "❯");
    }
    Ok(())
}

#[test]
fn onboarding_paints_surface_base_and_frameless_surface_input_at_80x24() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let theme = Theme::from_preset(ThemePreset::Charm);
    let base_bg = theme
        .surface_base
        .unwrap_or_else(|| unreachable!("Charm defines surface_base"));
    let input_bg = theme
        .surface_input
        .unwrap_or_else(|| unreachable!("Charm defines surface_input"));

    let mut state = AppState::new(ThemePreset::Charm);
    state.screen = Screen::Onboarding(Box::new(OnboardingState::new(
        "/home/alice/.config/kerm/.env".to_owned(),
        None,
    )));
    let buf = draw_buffer(&state, 80, 24)?;

    assert_eq!(buf[(0, 0)].bg, base_bg);
    assert_eq!(buf[(79, 23)].bg, base_bg);
    let input_cell = (0..24_u16).find_map(|y| {
        (0..80_u16).find_map(|x| {
            (buf[(x, y)].bg == input_bg && buf[(x, y)].symbol() == "┃").then_some((x, y))
        })
    });
    assert!(
        input_cell.is_some(),
        "expected frameless surface_input + `┃` on onboarding token input"
    );
    Ok(())
}

#[test]
fn monochrome_and_transparent_modes_keep_reset_colors_and_rounded_modal_fallback() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");

    // NO_COLOR monochrome mode: every cell uses Color::Reset fg/bg, Quick Switcher uses rounded border.
    let mut mono_state = ready_chat_state(Theme::monochrome())?;
    mono_state.overlay = Overlay::QuickSwitcher(QuickSwitcherState::default());
    let mono_buf = draw_buffer(&mono_state, 80, 24)?;
    for cell in mono_buf.content() {
        assert_eq!(cell.fg, Color::Reset);
        assert_eq!(cell.bg, Color::Reset);
    }
    let modal = mono_state.layout.get().overlay_modal;
    assert_eq!(mono_buf[(modal.x, modal.y)].symbol(), "╭");
    assert_eq!(mono_buf[(modal.x, modal.y + 1)].symbol(), "│");
    assert_eq!(mono_buf[(modal.x, modal.bottom() - 1)].symbol(), "╰");

    // Transparent mode (all surfaces None): Color::Reset bg, `│` vertical divider, rounded modal border.
    let mut transparent = Theme::from_preset(ThemePreset::Charm);
    transparent.surface_base = None;
    transparent.surface_panel = None;
    transparent.surface_input = None;
    transparent.surface_elevated = None;
    let mut trans_state = ready_chat_state(transparent)?;
    trans_state.overlay = Overlay::QuickSwitcher(QuickSwitcherState::default());
    let trans_buf = draw_buffer(&trans_state, 80, 24)?;
    assert_eq!(trans_buf[(0, 0)].bg, Color::Reset);
    assert_eq!(trans_buf[(28, 0)].symbol(), "│");
    let t_modal = trans_state.layout.get().overlay_modal;
    assert_eq!(trans_buf[(t_modal.x, t_modal.y)].symbol(), "╭");
    Ok(())
}

#[test]
fn thread_split_pane_and_files_search_spacer_align_with_tonal_surfaces() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let theme = Theme::from_preset(ThemePreset::Charm);
    let panel_bg = theme
        .surface_panel
        .unwrap_or_else(|| unreachable!("Charm defines surface_panel"));
    let input_bg = theme
        .surface_input
        .unwrap_or_else(|| unreachable!("Charm defines surface_input"));
    let elevated_bg = theme
        .surface_elevated
        .unwrap_or_else(|| unreachable!("Charm defines surface_elevated"));

    // Wide split thread pane paints surface_panel and omits vertical `│` divider glyph.
    let mut state = ready_chat_state(theme)?;
    let ch_id = state.channels[0].id;
    let root = state.stream.buffer.posts[0].clone();
    let _ = state.open_thread(ch_id, root);
    let buf = draw_buffer(&state, 120, 36)?;
    let thread_area = state.layout.get().thread_area;
    assert!(thread_area.width > 0);
    assert_eq!(buf[(thread_area.x, thread_area.y)].bg, panel_bg);
    assert_eq!(buf[(thread_area.x, thread_area.y + 2)].bg, panel_bg);
    let seam_x = thread_area.x.saturating_sub(1);
    assert_ne!(buf[(seam_x, thread_area.y + 2)].symbol(), "│");

    // Search modal Files tab has a 1-row blank spacer between surface_input and filter chips.
    state.thread = None;
    let mut search = SearchModalState::open_search("", &state.theme);
    search.tab = crate::state::SearchTab::Files;
    state.overlay = Overlay::Search(Box::new(search));
    let sbuf = draw_buffer(&state, 80, 24)?;
    let modal = state.layout.get().overlay_modal;
    let input_x = modal.x + 3;
    let input_y = modal.y + 5;
    assert_eq!(sbuf[(input_x, input_y)].bg, input_bg);
    assert_eq!(sbuf[(input_x, input_y + 1)].symbol(), " ");
    assert_eq!(sbuf[(input_x, input_y + 1)].bg, elevated_bg);
    Ok(())
}
