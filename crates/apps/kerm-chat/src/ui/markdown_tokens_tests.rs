//! Deterministic `TestBackend` tests for `@mention`, `#hashtag`, and `~channel` Markdown
//! highlighting in rendered chat message bodies.

use kerm_tui::{Theme, ThemePreset};
use ratatui::{
    Terminal,
    backend::TestBackend,
    buffer::{Buffer, Cell},
    style::{Color, Modifier},
};
use uuid::Uuid;

use crate::{
    state::AppState,
    test_helpers::{ready_general_state, test_post},
    ui::draw,
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const SAMPLE_BODY: &str = "\
Ping @all and @alice in ~general #rust
Inline `@bob` https://example.com/~u#h ~~strike~~
```
@carol #code ~chan
```";

fn render_post_buffer(theme: Theme, body: &str) -> Result<Buffer, std::convert::Infallible> {
    let (mut state, ch_id) = ready_general_state();
    state.theme = theme;
    let post = test_post(Uuid::from_u128(301), ch_id, Uuid::from_u128(10), body);
    state.stream.buffer.posts = vec![post];
    state.stream.bump_revision();
    render_buffer(&state, 80, 24)
}

fn render_buffer(
    state: &AppState,
    width: u16,
    height: u16,
) -> Result<Buffer, std::convert::Infallible> {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend)?;
    terminal.draw(|frame| draw(frame, state))?;
    Ok(terminal.backend().buffer().clone())
}

fn find_token_cells<'a>(buf: &'a Buffer, needle: &str) -> Option<Vec<&'a Cell>> {
    let width = buf.area.width;
    let height = buf.area.height;
    let needle_chars: Vec<char> = needle.chars().collect();
    for y in 0..height {
        let row: Vec<&Cell> = (0..width).map(|x| &buf[(x, y)]).collect();
        let row_str: String = row.iter().map(|c| c.symbol()).collect();
        if let Some(byte_pos) = row_str.find(needle) {
            let char_start = row_str[..byte_pos].chars().count();
            let char_end = char_start + needle_chars.len();
            if char_end <= row.len() {
                return Some(row[char_start..char_end].to_vec());
            }
        }
    }
    None
}

#[test]
fn chat_message_highlights_tokens_in_color_theme_at_80x24() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let theme = Theme::from_preset(ThemePreset::Charm);
    let buf = render_post_buffer(theme, SAMPLE_BODY)?;

    let all_cells = find_token_cells(&buf, "@all").ok_or("missing @all")?;
    assert!(
        all_cells
            .iter()
            .all(|c| c.fg == theme.badge_mention && c.modifier.contains(Modifier::BOLD))
    );

    let alice_cells = find_token_cells(&buf, "@alice").ok_or("missing @alice")?;
    assert!(
        alice_cells
            .iter()
            .all(|c| c.fg == theme.accent && c.modifier.contains(Modifier::BOLD))
    );

    let general_cells = find_token_cells(&buf, "~general").ok_or("missing ~general")?;
    assert!(
        general_cells
            .iter()
            .all(|c| c.fg == theme.accent_secondary && c.modifier.contains(Modifier::BOLD))
    );

    let rust_cells = find_token_cells(&buf, "#rust").ok_or("missing #rust")?;
    assert!(
        rust_cells
            .iter()
            .all(|c| c.fg == theme.accent_secondary && !c.modifier.contains(Modifier::BOLD))
    );
    Ok(())
}

#[test]
fn chat_message_skips_code_urls_and_strikethrough_at_80x24() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let theme = Theme::from_preset(ThemePreset::Charm);
    let buf = render_post_buffer(theme, SAMPLE_BODY)?;

    for code_token in ["@bob", "@carol"] {
        let cells = find_token_cells(&buf, code_token).ok_or("missing code token")?;
        assert!(
            cells
                .iter()
                .all(|c| !c.modifier.contains(Modifier::BOLD) && c.fg != theme.accent)
        );
    }

    let url_cells = find_token_cells(&buf, "https://example.com/~u#h").ok_or("missing URL")?;
    assert!(url_cells.iter().all(|c| {
        c.fg == theme.accent_secondary
            && c.modifier.contains(Modifier::UNDERLINED)
            && !c.modifier.contains(Modifier::BOLD)
    }));

    let strike_cells = find_token_cells(&buf, "strike").ok_or("missing strike")?;
    assert!(strike_cells.iter().all(
        |c| c.modifier.contains(Modifier::CROSSED_OUT) && !c.modifier.contains(Modifier::BOLD)
    ));
    Ok(())
}

#[test]
fn chat_message_highlights_tokens_in_no_color_mode_at_80x24() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let buf = render_post_buffer(Theme::monochrome(), SAMPLE_BODY)?;

    let expected = [
        ("@all", Modifier::BOLD | Modifier::UNDERLINED),
        ("@alice", Modifier::BOLD),
        ("~general", Modifier::UNDERLINED),
        ("#rust", Modifier::ITALIC),
    ];
    for (token, modifier) in expected {
        let cells = find_token_cells(&buf, token).ok_or("missing mono token")?;
        assert!(
            cells
                .iter()
                .all(|c| c.fg == Color::Reset && c.modifier.contains(modifier)),
            "unexpected mono styling for {token}"
        );
    }
    Ok(())
}
