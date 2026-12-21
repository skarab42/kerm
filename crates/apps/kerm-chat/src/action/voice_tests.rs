//! Deterministic TEA reducer tests for voice message actions:
//! `ToggleTranscript` (`Space`), `Copy` (`y`), `OpenMedia` (`o`), and `SaveMedia` (`s`).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::{
    Subdomain,
    models::{
        channel::Channel,
        post::{Post, VOICE_POST_TYPE},
        server::Server,
        user::{CurrentUser, User},
    },
};
use kerm_chat_core::messages::VOICE_TRANSCRIPT_COLLAPSE_CHARS;
use kerm_chat_rt::{ConnectionState, RealtimeEvent};
use kerm_tui::ThemePreset;
use serde_json::json;
use uuid::Uuid;

use super::{
    Action, Effect, MediaEffect,
    params::{CopyKind, DownloadAttachmentParams},
    reduce,
};
use crate::state::{AppState, FocusPane, TypingIndicator};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn seeded_state() -> Result<(AppState, Uuid, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Charm);
    let team_id = Uuid::from_u128(100);
    let me_id = Uuid::from_u128(10);
    let ch_id = Uuid::from_u128(1);
    let srv: Server = serde_json::from_value(json!({
        "id": team_id,
        "name": "acme",
        "display_name": "Acme",
        "team_id": team_id,
    }))?;
    let me: CurrentUser = serde_json::from_value(json!({
        "id": me_id,
        "user_id": 10,
        "username": "me",
    }))?;
    let ch: Channel = serde_json::from_value(json!({
        "id": ch_id,
        "team_id": team_id,
        "type": "O",
        "display_name": "General",
        "name": "general",
    }))?;
    state.servers = vec![srv];
    state.active_server_idx = 0;
    state.me = Some(me);
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.rebuild_sidebar();
    Ok((state, me_id, ch_id))
}

fn long_transcript_text() -> String {
    let words: Vec<&str> = std::iter::repeat_n("transcription", 40).collect();
    let joined = words.join(" ");
    assert!(joined.chars().count() > VOICE_TRANSCRIPT_COLLAPSE_CHARS);
    joined
}

fn voice_post(
    id: u128,
    channel_id: Uuid,
    user_id: Uuid,
    transcript: Option<&str>,
) -> Result<Post, serde_json::Error> {
    let transcript_json = transcript.map_or(serde_json::Value::Null, |t| json!({ "text": t }));
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "channel_id": channel_id,
        "user_id": user_id,
        "type": VOICE_POST_TYPE,
        "message": "",
        "create_at": 1_765_026_000_000_u64,
        "metadata": {
            "files": [{
                "id": "voice-file-1",
                "name": "voice.ogg",
                "extension": "ogg",
                "size": 45_678,
                "mime_type": "audio/ogg",
                "duration": 18.4,
                "transcript": transcript_json,
            }]
        }
    }))
}

#[test]
fn toggle_transcript_expands_and_collapses_in_channel_and_noops_otherwise() -> TestResult {
    let (mut state, me_id, ch_id) = seeded_state()?;
    let long_voice = voice_post(10, ch_id, me_id, Some(&long_transcript_text()))?;
    let short_voice = voice_post(11, ch_id, me_id, Some("Quick hello"))?;
    let pending_voice = voice_post(12, ch_id, me_id, None)?;
    let regular: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(13),
        "channel_id": ch_id,
        "user_id": me_id,
        "message": "plain text",
        "create_at": 1_765_026_030_000_u64,
    }))?;

    state.stream.buffer.posts = vec![
        long_voice.clone(),
        short_voice.clone(),
        pending_voice.clone(),
        regular.clone(),
    ];
    state.focus = FocusPane::Messages;

    // Truncated voice post toggles on Space and bumps posts_revision.
    state.stream.selected_post_id = Some(long_voice.id);
    let rev0 = state.stream.posts_revision;
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Char(' '))));
    assert_eq!(effects, Vec::new());
    assert!(state.stream.is_transcript_expanded(long_voice.id));
    assert_eq!(state.stream.posts_revision, rev0 + 1);

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char(' '))));
    assert!(!state.stream.is_transcript_expanded(long_voice.id));
    assert_eq!(state.stream.posts_revision, rev0 + 2);

    // Non-truncated voice, pending voice, and regular posts are no-ops.
    for other_id in [short_voice.id, pending_voice.id, regular.id] {
        let rev = state.stream.posts_revision;
        state.stream.selected_post_id = Some(other_id);
        let _ = reduce(&mut state, Action::Key(key(KeyCode::Char(' '))));
        assert!(!state.stream.is_transcript_expanded(other_id));
        assert_eq!(state.stream.posts_revision, rev);
    }
    Ok(())
}

#[test]
fn toggle_transcript_expands_and_collapses_independently_in_thread() -> TestResult {
    let (mut state, me_id, ch_id) = seeded_state()?;
    let long_voice = voice_post(14, ch_id, me_id, Some(&long_transcript_text()))?;
    state.stream.buffer.posts = vec![long_voice.clone()];
    let _ = state.open_thread(ch_id, long_voice.clone());
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.selected_post_id = Some(long_voice.id);
    }
    state.focus = FocusPane::ThreadMessages;

    let effects = reduce(&mut state, Action::Key(key(KeyCode::Char(' '))));
    assert_eq!(effects, Vec::new());
    assert!(
        state
            .thread
            .as_deref()
            .is_some_and(|t| t.stream.is_transcript_expanded(long_voice.id))
    );
    assert!(!state.stream.is_transcript_expanded(long_voice.id));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char(' '))));
    assert!(
        state
            .thread
            .as_deref()
            .is_some_and(|t| !t.stream.is_transcript_expanded(long_voice.id))
    );
    Ok(())
}

#[test]
fn copy_y_copies_full_voice_transcript_text_even_when_collapsed() -> TestResult {
    let (mut state, me_id, ch_id) = seeded_state()?;
    let full = long_transcript_text();
    let voice = voice_post(20, ch_id, me_id, Some(&full))?;
    state.stream.buffer.posts = vec![voice.clone()];
    state.stream.selected_post_id = Some(voice.id);
    state.focus = FocusPane::Messages;

    assert!(!state.stream.is_transcript_expanded(voice.id));
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Char('y'))));
    assert_eq!(
        effects,
        vec![Effect::Media(MediaEffect::CopyToClipboard {
            text: full,
            kind: CopyKind::Text,
        })]
    );
    Ok(())
}

#[test]
fn open_and_save_media_dispatch_download_on_voice_post() -> TestResult {
    let (mut state, me_id, ch_id) = seeded_state()?;
    let voice = voice_post(30, ch_id, me_id, Some("Hello voice"))?;
    state.stream.buffer.posts = vec![voice.clone()];
    state.stream.selected_post_id = Some(voice.id);
    state.focus = FocusPane::Messages;

    let open_effects = reduce(&mut state, Action::Key(key(KeyCode::Char('o'))));
    assert_eq!(
        open_effects,
        vec![Effect::Media(MediaEffect::DownloadAttachment(
            DownloadAttachmentParams {
                generation: state.workspace_generation,
                subdomain: Subdomain::parse("acme")?,
                file_id: "voice-file-1".to_owned(),
                filename: "voice.ogg".to_owned(),
                open_after: true,
            }
        ))]
    );

    let save_effects = reduce(&mut state, Action::Key(key(KeyCode::Char('s'))));
    assert_eq!(
        save_effects,
        vec![Effect::Media(MediaEffect::DownloadAttachment(
            DownloadAttachmentParams {
                generation: state.workspace_generation,
                subdomain: Subdomain::parse("acme")?,
                file_id: "voice-file-1".to_owned(),
                filename: "voice.ogg".to_owned(),
                open_after: false,
            }
        ))]
    );
    Ok(())
}

fn dispatch_recording(
    state: &mut AppState,
    channel_id: Uuid,
    parent_id: Option<Uuid>,
    user_id: Uuid,
) {
    let generation = state.workspace_generation;
    let _ = reduce(
        state,
        Action::Realtime {
            generation,
            event: RealtimeEvent::Recording {
                channel_id,
                parent_id,
                user_id,
            },
        },
    );
}

#[test]
fn realtime_recording_tracks_channel_and_thread_scopes_filters_and_clears_on_reconnect()
-> TestResult {
    let (mut state, me_id, ch_id) = seeded_state()?;
    let alice_id = Uuid::from_u128(50);
    let bob_id = Uuid::from_u128(51);
    let alice: User =
        serde_json::from_value(json!({ "id": alice_id, "user_id": 50, "username": "alice" }))?;
    let bob: User =
        serde_json::from_value(json!({ "id": bob_id, "user_id": 51, "username": "bob" }))?;
    state.users.insert(alice.id, alice);
    state.users.insert(bob.id, bob);

    let root = voice_post(40, ch_id, alice_id, Some("Root"))?;
    let _ = state.open_thread(ch_id, root.clone());

    // Self and unrelated channels are ignored.
    dispatch_recording(&mut state, ch_id, None, me_id);
    dispatch_recording(&mut state, Uuid::from_u128(999), None, alice_id);
    assert_eq!(state.recording_indicator(), None);

    // Channel-scoped and thread-scoped recordings stay isolated.
    dispatch_recording(&mut state, ch_id, None, alice_id);
    dispatch_recording(&mut state, ch_id, Some(root.id), bob_id);
    assert_eq!(
        state.recording_indicator(),
        Some(TypingIndicator::Single(Some("alice".to_owned())))
    );
    assert_eq!(
        state.thread_recording_indicator(ch_id, root.id),
        Some(TypingIndicator::Single(Some("bob".to_owned())))
    );

    // Reconnecting clears both channel and thread recording indicators.
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: RealtimeEvent::Connection(ConnectionState::Reconnecting {
                attempt: 1,
                delay_secs: 1,
            }),
        },
    );
    assert_eq!(state.recording_indicator(), None);
    assert_eq!(state.thread_recording_indicator(ch_id, root.id), None);
    Ok(())
}
