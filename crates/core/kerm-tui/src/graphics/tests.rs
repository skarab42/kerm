use ratatui::layout::Rect;

use super::{
    GraphicsProtocol, RgbaFrame, clear_hd_sequence, encode_hd_image, hd::encode_base64,
    render_frame_halfblocks,
};

#[test]
fn encodes_valid_sixel_and_kitty_streams() {
    let frame = RgbaFrame {
        width: 8,
        height: 8,
        rgba: [200, 80, 160, 255].repeat(64),
    };
    let area = Rect::new(4, 2, 20, 10);

    let sixel = encode_hd_image(GraphicsProtocol::Sixel, &frame, area);
    assert!(sixel.is_some());
    if let Some(img) = sixel {
        assert!(img.payload.starts_with("\x1bP0;1;0q"));
        assert!(img.payload.ends_with("\x1b\\"));
    }

    let kitty = encode_hd_image(GraphicsProtocol::Kitty, &frame, area);
    assert!(kitty.is_some());
    if let Some(img) = kitty {
        assert!(img.payload.starts_with("\x1b_Ga=T,f=32,"));
        assert!(img.payload.ends_with("\x1b\\"));
    }

    assert!(encode_hd_image(GraphicsProtocol::Halfblocks, &frame, area).is_none());
    assert_eq!(
        clear_hd_sequence(GraphicsProtocol::Kitty),
        "\x1b_Ga=d,d=A,q=2\x1b\\"
    );
    assert_eq!(clear_hd_sequence(GraphicsProtocol::Sixel), "");
    assert_eq!(clear_hd_sequence(GraphicsProtocol::Halfblocks), "");
    assert_eq!(encode_base64(b"kerm"), "a2VybQ==");
}

#[test]
fn renders_halfblocks_preserving_aspect_and_handles_empty() {
    let empty = RgbaFrame {
        width: 0,
        height: 0,
        rgba: Vec::new(),
    };
    assert_eq!(render_frame_halfblocks(&empty, 20, 10).len(), 0);

    let frame = RgbaFrame {
        width: 16,
        height: 8,
        rgba: [120, 200, 80, 255].repeat(16 * 8),
    };
    let lines = render_frame_halfblocks(&frame, 16, 8);
    assert_eq!(lines.len(), 4);
    assert!(lines[0].to_string().contains('▀'));
}

#[test]
fn parses_graphics_protocol_overrides_and_monochrome() {
    assert_eq!(
        GraphicsProtocol::parse_override("kitty"),
        Some(GraphicsProtocol::Kitty)
    );
    assert_eq!(
        GraphicsProtocol::parse_override("SIXEL"),
        Some(GraphicsProtocol::Sixel)
    );
    assert_eq!(
        GraphicsProtocol::parse_override("halfblocks"),
        Some(GraphicsProtocol::Halfblocks)
    );
    assert_eq!(
        GraphicsProtocol::parse_override("off"),
        Some(GraphicsProtocol::Halfblocks)
    );
    assert_eq!(GraphicsProtocol::parse_override("unknown"), None);
    assert_eq!(GraphicsProtocol::detect(true), GraphicsProtocol::Halfblocks);
    assert!(GraphicsProtocol::Kitty.is_hd());
    assert!(GraphicsProtocol::Sixel.is_hd());
    assert!(!GraphicsProtocol::Halfblocks.is_hd());
}

#[test]
fn encodes_multichunk_kitty_stream_with_continuation_flags() {
    let frame = RgbaFrame {
        width: 120,
        height: 80,
        rgba: [40, 120, 220, 255].repeat(120 * 80),
    };
    let area = Rect::new(0, 0, 40, 20);
    let img = encode_hd_image(GraphicsProtocol::Kitty, &frame, area);
    assert!(img.is_some());
    if let Some(img) = img {
        let chunks: Vec<&str> = img
            .payload
            .split("\x1b\\")
            .filter(|s| !s.is_empty())
            .collect();
        assert!(chunks.len() > 2, "expected >2 Kitty chunks");
        for chunk in &chunks[..chunks.len() - 1] {
            assert!(chunk.contains("m=1;"), "non-final chunk missing m=1");
        }
        assert!(
            chunks[chunks.len() - 1].contains("m=0;"),
            "final chunk missing m=0"
        );
    }
}

#[test]
fn handles_odd_heights_large_bounds_and_malformed_rgba_without_overflow() {
    let odd = RgbaFrame {
        width: 16,
        height: 5,
        rgba: [90, 140, 200, 255].repeat(16 * 5),
    };
    let lines = render_frame_halfblocks(&odd, 16, 40_000);
    assert_eq!(lines.len(), 3);

    let malformed = RgbaFrame {
        width: u32::MAX,
        height: u32::MAX,
        rgba: vec![1, 2, 3, 255],
    };
    assert_eq!(render_frame_halfblocks(&malformed, 8, 4).len(), 4);
    assert!(encode_hd_image(GraphicsProtocol::Kitty, &malformed, Rect::new(0, 0, 8, 4)).is_some());
}
