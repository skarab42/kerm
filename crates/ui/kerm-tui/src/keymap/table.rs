//! Generic [`Keymap`] dispatcher, conflict eviction, and reverse key-label lookup.

use std::{collections::BTreeMap, fmt::Debug, hash::Hash};

use termina::event::KeyEvent;
use tracing::warn;

use super::{
    format::{format_key_inputs, format_key_seq, format_key_seq_toml},
    input::key_event_to_input,
    keys::{Key, KeyInput, KeyMods, KeySeq, parse_key_seq},
};

/// Result of dispatching a [`KeyEvent`] through a [`Keymap`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DispatchOutcome<A> {
    /// Complete match against a bound key sequence.
    Matched(A),
    /// Partial prefix of a multi-key chord (carries the formatted prefix, e.g. `"g"`).
    Pending(String),
    /// Key event did not match any binding (or canceled a pending chord via `Esc`).
    Unmatched,
}

/// Generic keybinding table mapping key sequences to semantic actions `A`.
///
/// Supports multi-key chords (e.g. `g g`), layered user overrides with automatic conflict
/// eviction, unbinding via empty lists (`[]`), and reverse lookup for help bars and modals.
#[derive(Debug, Clone)]
pub struct Keymap<A> {
    pending: Vec<KeyInput>,
    bindings: BTreeMap<A, Vec<KeySeq>>,
}

impl<A> Default for Keymap<A> {
    fn default() -> Self {
        let (pending, bindings) = Default::default();
        Self { pending, bindings }
    }
}

impl<A> Keymap<A>
where
    A: Copy + Eq + Ord + Hash + Debug,
{
    /// Builds a [`Keymap`] from preset default `(action, key_specs)` pairs.
    #[must_use]
    pub fn from_defaults(defaults: &[(A, &[&str])]) -> Self {
        let mut map = Self::default();
        for &(action, specs) in defaults {
            let seqs = parse_spec_list(specs.iter().copied(), action);
            map.insert_action_seqs(action, seqs);
        }
        map
    }

    /// Applies user override bindings on top of the current table.
    ///
    /// - An empty `Vec<String>` explicitly unbinds the action.
    /// - Valid key sequences evict any conflicting (identical, prefix, or extension) sequences
    ///   from other actions so user overrides always win cleanly.
    /// - If a non-empty override list contains only invalid key specs, the previous binding is
    ///   preserved and warnings are logged.
    pub fn apply_overrides(&mut self, overrides: &BTreeMap<A, Vec<String>>) {
        for (&action, specs) in overrides {
            if specs.is_empty() {
                self.bindings.insert(action, Vec::new());
                continue;
            }
            let seqs = parse_spec_list(specs.iter().map(String::as_str), action);
            if seqs.is_empty() {
                warn!(
                    ?action,
                    "all override key specs were invalid; keeping previous binding"
                );
                continue;
            }
            self.insert_action_seqs(action, seqs);
        }
        self.pending.clear();
    }

    /// Dispatches a [`KeyEvent`] against the table.
    ///
    /// Pressing `Esc` while a multi-key chord is pending cancels the pending state and returns
    /// [`DispatchOutcome::Unmatched`]. Key-release and modifier-only events are ignored without
    /// disturbing an active pending chord.
    pub fn dispatch(&mut self, key: KeyEvent) -> DispatchOutcome<A> {
        let Some(input) = key_event_to_input(key) else {
            return DispatchOutcome::Unmatched;
        };
        if !self.pending.is_empty() && input == KeyInput::from(Key::Esc) {
            self.pending.clear();
            return DispatchOutcome::Unmatched;
        }
        self.pending.push(input);
        if let Some(action) = self.find_exact_match(&self.pending) {
            self.pending.clear();
            return DispatchOutcome::Matched(action);
        }
        if self.has_strict_prefix(&self.pending) {
            return DispatchOutcome::Pending(format_key_inputs(&self.pending));
        }
        self.pending.clear();
        DispatchOutcome::Unmatched
    }

    /// Returns `true` when a multi-key chord prefix is currently pending.
    #[must_use]
    pub const fn is_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Returns the formatted pending chord prefix, if any.
    #[must_use]
    pub fn pending_prefix(&self) -> Option<String> {
        (!self.pending.is_empty()).then(|| format_key_inputs(&self.pending))
    }

    /// Clears any in-progress multi-key chord state.
    pub fn reset_pending(&mut self) {
        self.pending.clear();
    }

    /// Returns the primary (first) formatted keycap string bound to `action`, if any.
    #[must_use]
    pub fn primary_key(&self, action: A) -> Option<String> {
        self.bindings
            .get(&action)
            .and_then(|seqs| seqs.first())
            .map(format_key_seq)
    }

    /// Returns the first formatted keycap string bound to `action` whose leading key is not a
    /// bare printable character (safe for filterable text-input modals where bare printable
    /// characters route to the query box).
    #[must_use]
    pub fn primary_non_printable_key(&self, action: A) -> Option<String> {
        self.bindings
            .get(&action)?
            .iter()
            .find(|seq| !starts_with_bare_printable(seq))
            .map(format_key_seq)
    }

    /// Returns all formatted keycap strings bound to `action` in priority order.
    #[must_use]
    pub fn display_keys(&self, action: A) -> Vec<String> {
        self.bindings
            .get(&action)
            .map_or_default(|seqs| seqs.iter().map(format_key_seq).collect())
    }

    /// Returns all canonical parseable TOML key specs bound to `action` in priority order.
    #[must_use]
    pub fn toml_keys(&self, action: A) -> Vec<String> {
        self.bindings
            .get(&action)
            .map_or_default(|seqs| seqs.iter().map(format_key_seq_toml).collect())
    }

    /// Joins all formatted keycap strings bound to `action` with `sep`, returning `None` if unbound.
    #[must_use]
    pub fn formatted_keys(&self, action: A, sep: &str) -> Option<String> {
        let keys = self.display_keys(action);
        (!keys.is_empty()).then(|| keys.join(sep))
    }

    fn find_exact_match(&self, candidate: &[KeyInput]) -> Option<A> {
        self.bindings.iter().find_map(|(&action, seqs)| {
            seqs.iter()
                .any(|seq| seq.as_slice() == candidate)
                .then_some(action)
        })
    }

    fn has_strict_prefix(&self, candidate: &[KeyInput]) -> bool {
        self.bindings.values().flatten().any(|seq| {
            let slice = seq.as_slice();
            slice.len() > candidate.len() && slice.starts_with(candidate)
        })
    }

    fn insert_action_seqs(&mut self, action: A, seqs: Vec<KeySeq>) {
        let mut deduped: Vec<KeySeq> = Vec::with_capacity(seqs.len());
        for seq in seqs {
            self.evict_conflicts(action, &seq);
            if !deduped.iter().any(|existing| seqs_conflict(existing, &seq)) {
                deduped.push(seq);
            }
        }
        self.bindings.insert(action, deduped);
    }

    fn evict_conflicts(&mut self, incoming_action: A, incoming: &KeySeq) {
        for (&existing_action, seqs) in &mut self.bindings {
            if existing_action == incoming_action {
                continue;
            }
            seqs.retain(|existing| {
                let conflict = seqs_conflict(existing, incoming);
                if conflict {
                    warn!(
                        evicted_action = ?existing_action,
                        incoming_action = ?incoming_action,
                        evicted_key = %format_key_seq(existing),
                        incoming_key = %format_key_seq(incoming),
                        "evicted conflicting keybinding"
                    );
                }
                !conflict
            });
        }
    }
}

fn parse_spec_list<'a, A: Debug>(specs: impl Iterator<Item = &'a str>, action: A) -> Vec<KeySeq> {
    let mut seqs = Vec::new();
    for spec in specs {
        match parse_key_seq(spec) {
            Ok(seq) => seqs.push(seq),
            Err(err) => {
                warn!(?action, spec, error = %err, "ignoring invalid keybinding spec");
            }
        }
    }
    seqs
}

fn seqs_conflict(a: &KeySeq, b: &KeySeq) -> bool {
    let (sa, sb) = (a.as_slice(), b.as_slice());
    sa.starts_with(sb) || sb.starts_with(sa)
}

fn starts_with_bare_printable(seq: &KeySeq) -> bool {
    let Some(first) = seq.as_slice().first() else {
        return false;
    };
    matches!(first.key, Key::Char(_) | Key::Space)
        && !first
            .mods
            .intersects(KeyMods::CTRL | KeyMods::ALT | KeyMods::SUPER)
}
