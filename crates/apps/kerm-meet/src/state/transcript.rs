//! Cached pre-wrapped room chat transcript layout and viewport anchor tracking.

use std::collections::VecDeque;

use kerm_meet_rt::RoomMessage;
use kerm_tui::{
    Theme, format_hhmm, format_multiline_text, sanitize_terminal_text, wrap_styled_spans,
};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

/// Maximum number of chat messages retained per active room.
pub(crate) const MAX_CHAT_MESSAGES: usize = 500;

/// Maximum gap (5 minutes) for grouping consecutive messages from the same sender.
const AUTHOR_GROUP_WINDOW_MS: i64 = 5 * 60 * 1000;

/// Left gutter drawn before each chat header and wrapped body line (`"  ▎ "`, 4 display columns).
const CHAT_GUTTER: &str = "  ▎ ";
const CHAT_GUTTER_WIDTH: usize = 4;

/// Uniform right breathing margin mirroring the 2-column left gutter padding.
const CHAT_RIGHT_MARGIN: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TranscriptCacheKey {
    messages_revision: u64,
    first_message_seq: u64,
    message_count: usize,
    theme: Theme,
    width: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ViewportAnchor {
    message_seq: u64,
    line_in_message: usize,
    source_scroll_offset: u16,
    effective_scroll: u16,
}

/// Inputs required to synchronize and slice [`ChatTranscriptCache`] for a frame.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TranscriptViewRequest<'a> {
    pub(crate) messages: &'a VecDeque<RoomMessage>,
    pub(crate) messages_revision: u64,
    pub(crate) first_message_seq: u64,
    pub(crate) theme: &'a Theme,
    pub(crate) width: u16,
    pub(crate) height: u16,
    pub(crate) scroll_offset: u16,
}

/// Resolved viewport slice bounds and scroll metrics for a single render frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TranscriptViewport {
    pub(crate) scroll_y: usize,
    pub(crate) max_scroll: u16,
    pub(crate) effective_scroll: u16,
}

/// Cached pre-wrapped transcript lines reused across video-only and tick redraws.
#[derive(Debug, Default)]
pub(crate) struct ChatTranscriptCache {
    key: Option<TranscriptCacheKey>,
    wrapped_lines: Vec<Line<'static>>,
    message_start_lines: Vec<usize>,
    anchor: Option<ViewportAnchor>,
    #[cfg(test)]
    pub(crate) rebuilds: usize,
}

impl ChatTranscriptCache {
    /// Clears all cached wrapped lines and any active viewport anchor.
    pub(crate) fn clear(&mut self) {
        self.key = None;
        self.wrapped_lines.clear();
        self.message_start_lines.clear();
        self.anchor = None;
    }

    /// Clears the active viewport anchor (used when returning to bottom-follow mode).
    pub(crate) const fn clear_anchor(&mut self) {
        self.anchor = None;
    }

    /// Consumes the active anchor and returns its last rendered effective scroll offset.
    pub(crate) fn take_anchored_scroll_offset(&mut self) -> Option<u16> {
        self.anchor.take().map(|anchor| anchor.effective_scroll)
    }

    /// Ensures the cached wrapped layout matches `req` and resolves the anchored viewport slice.
    pub(crate) fn prepare_viewport(
        &mut self,
        req: TranscriptViewRequest<'_>,
    ) -> TranscriptViewport {
        self.ensure_layout(req);
        let max_scroll_usize = self
            .wrapped_lines
            .len()
            .saturating_sub(usize::from(req.height));
        let max_scroll = u16::try_from(max_scroll_usize).unwrap_or(u16::MAX);
        let (scroll_y, effective_scroll) = self.resolve_scroll(
            req.first_message_seq,
            req.scroll_offset,
            max_scroll_usize,
            max_scroll,
        );
        TranscriptViewport {
            scroll_y,
            max_scroll,
            effective_scroll,
        }
    }

    /// Returns borrowed Ratatui lines for the visible `[scroll_y..scroll_y + height)` slice.
    #[must_use]
    pub(crate) fn visible_lines(&self, scroll_y: usize, height: usize) -> Vec<Line<'_>> {
        let end = scroll_y
            .saturating_add(height)
            .min(self.wrapped_lines.len());
        let start = scroll_y.min(end);
        self.wrapped_lines[start..end]
            .iter()
            .map(|line| {
                Line::from_iter(
                    line.spans
                        .iter()
                        .map(|s| Span::styled(s.content.as_ref(), s.style)),
                )
            })
            .collect()
    }

    fn ensure_layout(&mut self, req: TranscriptViewRequest<'_>) {
        let next_key = TranscriptCacheKey {
            messages_revision: req.messages_revision,
            first_message_seq: req.first_message_seq,
            message_count: req.messages.len(),
            theme: *req.theme,
            width: req.width,
        };
        if self.key == Some(next_key) {
            return;
        }
        self.rebuild(req.messages, req.theme, req.width);
        self.key = Some(next_key);
        #[cfg(test)]
        {
            self.rebuilds = self.rebuilds.saturating_add(1);
        }
    }

    fn rebuild(&mut self, messages: &VecDeque<RoomMessage>, theme: &Theme, width: u16) {
        self.wrapped_lines.clear();
        self.message_start_lines.clear();
        self.message_start_lines.reserve(messages.len());

        let body_width = usize::from(width)
            .saturating_sub(CHAT_GUTTER_WIDTH + CHAT_RIGHT_MARGIN)
            .max(1);
        let mut prev_sender: Option<(&str, i64)> = None;

        for msg in messages {
            let grouped = prev_sender.is_some_and(|(id, ts)| {
                id == msg.sender_id && msg.timestamp_ms.saturating_sub(ts) <= AUTHOR_GROUP_WINDOW_MS
            });
            if !grouped && prev_sender.is_some() {
                self.wrapped_lines.push(Line::default());
            }
            self.message_start_lines.push(self.wrapped_lines.len());
            if !grouped {
                append_header_rows(&mut self.wrapped_lines, msg, theme, body_width);
            }
            append_body_rows(&mut self.wrapped_lines, msg, theme, body_width);
            prev_sender = Some((msg.sender_id.as_str(), msg.timestamp_ms));
        }
    }

    fn resolve_scroll(
        &mut self,
        first_message_seq: u64,
        scroll_offset: u16,
        max_scroll_usize: usize,
        max_scroll: u16,
    ) -> (usize, u16) {
        if scroll_offset == 0 || max_scroll_usize == 0 {
            self.anchor = None;
            return (max_scroll_usize, 0);
        }
        if let Some(anchor) = self.anchor
            && anchor.source_scroll_offset == scroll_offset
        {
            let scroll_y = self
                .resolve_anchor_line(first_message_seq, anchor)
                .min(max_scroll_usize);
            let effective_scroll =
                u16::try_from(max_scroll_usize.saturating_sub(scroll_y)).unwrap_or(u16::MAX);
            self.anchor = Some(ViewportAnchor {
                effective_scroll,
                ..anchor
            });
            return (scroll_y, effective_scroll);
        }
        let effective_scroll = scroll_offset.min(max_scroll);
        let scroll_y = max_scroll_usize.saturating_sub(usize::from(effective_scroll));
        self.anchor =
            self.anchor_for_line(first_message_seq, scroll_y, scroll_offset, effective_scroll);
        (scroll_y, effective_scroll)
    }

    fn resolve_anchor_line(&self, first_message_seq: u64, anchor: ViewportAnchor) -> usize {
        if anchor.message_seq < first_message_seq {
            return 0;
        }
        let Ok(idx) = usize::try_from(anchor.message_seq - first_message_seq) else {
            return 0;
        };
        let Some(&msg_start) = self.message_start_lines.get(idx) else {
            return self.wrapped_lines.len();
        };
        let msg_end = self
            .message_start_lines
            .get(idx + 1)
            .copied()
            .unwrap_or(self.wrapped_lines.len());
        let max_in_msg = msg_end.saturating_sub(msg_start).saturating_sub(1);
        msg_start.saturating_add(anchor.line_in_message.min(max_in_msg))
    }

    fn anchor_for_line(
        &self,
        first_message_seq: u64,
        scroll_y: usize,
        source_scroll_offset: u16,
        effective_scroll: u16,
    ) -> Option<ViewportAnchor> {
        if self.message_start_lines.is_empty() {
            return None;
        }
        let idx = self
            .message_start_lines
            .partition_point(|&start| start <= scroll_y)
            .saturating_sub(1);
        let msg_start = self.message_start_lines[idx];
        let message_seq = first_message_seq.wrapping_add(u64::try_from(idx).unwrap_or(u64::MAX));
        Some(ViewportAnchor {
            message_seq,
            line_in_message: scroll_y.saturating_sub(msg_start),
            source_scroll_offset,
            effective_scroll,
        })
    }
}

fn append_header_rows(
    lines: &mut Vec<Line<'static>>,
    msg: &RoomMessage,
    theme: &Theme,
    body_width: usize,
) {
    let nick = sanitize_terminal_text(&msg.sender_nick);
    let ts = format_hhmm(msg.timestamp_ms);
    let header = vec![
        Span::styled(
            nick.clone(),
            Style::default()
                .fg(theme.nick_color(&nick))
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("  {ts}"), Style::default().fg(theme.text_muted)),
    ];
    append_wrapped_gutter_rows(lines, header, theme, body_width);
}

fn append_body_rows(
    lines: &mut Vec<Line<'static>>,
    msg: &RoomMessage,
    theme: &Theme,
    body_width: usize,
) {
    let body = format_multiline_text(&msg.body);
    let text_style = Style::default().fg(theme.text);
    for body_line in body.lines() {
        let span = Span::styled(body_line.to_owned(), text_style);
        append_wrapped_gutter_rows(lines, vec![span], theme, body_width);
    }
}

fn append_wrapped_gutter_rows(
    lines: &mut Vec<Line<'static>>,
    spans: Vec<Span<'static>>,
    theme: &Theme,
    body_width: usize,
) {
    let gutter_style = Style::default().fg(theme.divider);
    for row in wrap_styled_spans(spans, body_width) {
        let mut out = Vec::with_capacity(row.len() + 1);
        out.push(Span::styled(CHAT_GUTTER, gutter_style));
        out.extend(row);
        lines.push(Line::from(out));
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use kerm_meet_rt::RoomMessage;
    use kerm_tui::{Theme, ThemePreset};

    use super::{CHAT_RIGHT_MARGIN, ChatTranscriptCache, TranscriptViewRequest};

    #[test]
    fn wrapped_room_messages_reserve_two_column_right_margin() {
        let mut messages = VecDeque::new();
        messages.push_back(RoomMessage {
            sender_id: "alice".to_owned(),
            sender_nick: "Alice".to_owned(),
            body: "Long wrapped room chat message that should never touch the right edge of the viewport.".to_owned(),
            timestamp_ms: 1_765_026_000_000,
            is_self: false,
        });
        let theme = Theme::from_preset(ThemePreset::Charm);
        let width: u16 = 40;
        let mut cache = ChatTranscriptCache::default();
        let vp = cache.prepare_viewport(TranscriptViewRequest {
            messages: &messages,
            messages_revision: 1,
            first_message_seq: 0,
            theme: &theme,
            width,
            height: 10,
            scroll_offset: 0,
        });
        let lines = cache.visible_lines(vp.scroll_y, 10);
        assert!(lines.len() >= 3);
        let max_allowed = usize::from(width) - CHAT_RIGHT_MARGIN;
        for line in &lines {
            assert!(
                line.width() <= max_allowed,
                "line width {} exceeded max {} ({line:?})",
                line.width(),
                max_allowed
            );
        }
    }
}
