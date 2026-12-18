//! Unit tests for `kerm_tui::notify` capability detection, OSC encoders, and sanitization.

use std::collections::HashMap;

use super::{
    BEL, NotifyCapabilities, NotifyTerminalHint, NotifyTransport, encode_osc0_title, encode_osc9,
    encode_osc99, encode_osc777, wrap_tmux_passthrough,
};

fn env_caps(vars: &[(&str, &str)]) -> NotifyCapabilities {
    let map: HashMap<&str, &str> = vars.iter().copied().collect();
    NotifyCapabilities::detect_from_env(|key| map.get(key).map(|v| (*v).to_owned()))
}

#[test]
fn detects_kitty_osc99_and_tmux_flag() {
    let caps = env_caps(&[("KITTY_WINDOW_ID", "1"), ("TMUX", "/tmp/tmux-1000/default")]);
    assert_eq!(caps.transport, NotifyTransport::Osc99);
    assert_eq!(caps.hint, NotifyTerminalHint::Kitty);
    assert!(caps.in_tmux);
    assert!(!caps.over_ssh);
}

#[test]
fn detects_osc777_terminals() {
    for (vars, expected_hint) in [
        (
            vec![("GHOSTTY_RESOURCES_DIR", "/usr/share/ghostty")],
            NotifyTerminalHint::Ghostty,
        ),
        (
            vec![("TERM_PROGRAM", "ghostty")],
            NotifyTerminalHint::Ghostty,
        ),
        (
            vec![("TERM_PROGRAM", "WezTerm")],
            NotifyTerminalHint::WezTerm,
        ),
        (vec![("VTE_VERSION", "7600")], NotifyTerminalHint::Vte),
        (vec![("TERM", "foot-extra")], NotifyTerminalHint::Foot),
    ] {
        let caps = env_caps(&vars);
        assert_eq!(caps.transport, NotifyTransport::Osc777);
        assert_eq!(caps.hint, expected_hint);
    }
}

#[test]
fn detects_osc9_terminals() {
    let iterm = env_caps(&[("TERM_PROGRAM", "iTerm.app")]);
    assert_eq!(iterm.transport, NotifyTransport::Osc9);
    assert_eq!(iterm.hint, NotifyTerminalHint::ITerm2);

    let warp = env_caps(&[("TERM_PROGRAM", "WarpTerminal")]);
    assert_eq!(warp.transport, NotifyTransport::Osc9);
    assert_eq!(warp.hint, NotifyTerminalHint::Warp);
}

#[test]
fn ssh_never_selects_native_os_and_preserves_outer_osc_terminal() {
    let plain_ssh = env_caps(&[("SSH_CONNECTION", "10.0.0.1 54321 10.0.0.2 22")]);
    assert_eq!(plain_ssh.transport, NotifyTransport::Osc9);
    assert_eq!(plain_ssh.hint, NotifyTerminalHint::Ssh);
    assert!(plain_ssh.over_ssh);

    let ssh_kitty = env_caps(&[("SSH_TTY", "/dev/pts/1"), ("KITTY_WINDOW_ID", "7")]);
    assert_eq!(ssh_kitty.transport, NotifyTransport::Osc99);
    assert_eq!(ssh_kitty.hint, NotifyTerminalHint::Kitty);
    assert!(ssh_kitty.over_ssh);
}

#[test]
fn local_terminal_without_osc_support_selects_native_os() {
    let wt = env_caps(&[("WT_SESSION", "abc-123")]);
    assert_eq!(wt.transport, NotifyTransport::NativeOs);
    assert_eq!(wt.hint, NotifyTerminalHint::NativeOs);
    assert!(!wt.in_tmux);
    assert!(!wt.over_ssh);

    let apple = env_caps(&[("TERM_PROGRAM", "Apple_Terminal")]);
    assert_eq!(apple.transport, NotifyTransport::NativeOs);
}

#[test]
fn encodes_osc9_plain_and_tmux() {
    assert_eq!(
        encode_osc9("#general", "Alice: hi", false),
        "\x1b]9;#general: Alice: hi\x07"
    );
    assert_eq!(encode_osc9("#general", "", false), "\x1b]9;#general\x07");
    assert_eq!(
        encode_osc9("#general", "hi", true),
        "\x1bPtmux;\x1b\x1b]9;#general: hi\x07\x1b\\"
    );
}

#[test]
fn encodes_osc777_strips_semicolons_and_wraps_tmux() {
    assert_eq!(
        encode_osc777("#dev;ops", "a;b;c", false),
        "\x1b]777;notify;#devops;abc\x07"
    );
    assert_eq!(
        encode_osc777("#dev", "hello", true),
        "\x1bPtmux;\x1b\x1b]777;notify;#dev;hello\x07\x1b\\"
    );
}

#[test]
fn encodes_osc99_title_and_body_with_tmux_passthrough() {
    assert_eq!(
        encode_osc99("kerm", "#dev", "hello", false),
        "\x1b]99;i=kerm:d=0:p=title;#dev\x1b\\\x1b]99;i=kerm:d=1:p=body;hello\x1b\\"
    );
    assert_eq!(
        encode_osc99("kerm", "#dev", "", false),
        "\x1b]99;i=kerm:d=1:p=title;#dev\x1b\\"
    );
    let wrapped = encode_osc99("kerm", "#dev", "hi", true);
    assert!(wrapped.starts_with("\x1bPtmux;\x1b\x1b]99;"));
    assert!(wrapped.ends_with("\x1b\x1b\\\x1b\\"));
}

#[test]
fn encodes_osc0_title_and_strips_escape_injections() {
    assert_eq!(
        encode_osc0_title("(3) kerm-chat"),
        "\x1b]0;(3) kerm-chat\x07"
    );
    let malicious = "ok\x07\x1b]52;c;ZXZpbA==\x1b\\\r\n\x1b[31mred\x7f";
    let encoded = encode_osc0_title(malicious);
    assert!(encoded.starts_with("\x1b]0;"));
    assert!(encoded.ends_with('\x07'));
    let inner = &encoded[4..encoded.len() - 1];
    assert!(!inner.contains('\x1b'));
    assert!(!inner.contains('\x07'));
    assert!(!inner.contains('\r'));
    assert!(!inner.contains('\n'));
    assert!(!inner.contains('\x7f'));
    assert_eq!(BEL, "\x07");
}

#[test]
fn wrap_tmux_passthrough_doubles_esc_only_when_in_tmux() {
    assert_eq!(
        wrap_tmux_passthrough("\x1b]9;hi\x07", false),
        "\x1b]9;hi\x07"
    );
    assert_eq!(
        wrap_tmux_passthrough("\x1b]9;hi\x07", true),
        "\x1bPtmux;\x1b\x1b]9;hi\x07\x1b\\"
    );
}

#[test]
fn window_title_reset_only_emits_once_after_modification() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let modified = AtomicBool::new(false);
    let mut emitted = Vec::new();
    assert!(!super::reset_window_title_if_modified_with(
        &modified,
        |seq| {
            emitted.push(seq.to_owned());
        }
    ));
    assert_eq!(emitted, Vec::<String>::new());

    modified.store(true, Ordering::Relaxed);
    assert!(super::reset_window_title_if_modified_with(
        &modified,
        |seq| {
            emitted.push(seq.to_owned());
        }
    ));
    assert_eq!(emitted, vec!["\x1b]0;\x07".to_owned()]);

    assert!(!super::reset_window_title_if_modified_with(
        &modified,
        |seq| {
            emitted.push(seq.to_owned());
        }
    ));
    assert_eq!(emitted.len(), 1);
}
