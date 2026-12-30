//! Generic immutable [`Keymap`] lookup table, conflict eviction, and reverse key-label lookup.

use std::{collections::BTreeMap, fmt::Debug, hash::Hash};

use tracing::warn;

use super::{
    chord::LayerMatch,
    format::{format_key_seq, format_key_seq_toml},
    keys::{Key, KeyInput, KeyMods, KeySeq, parse_key_seq},
};

/// Generic immutable keybinding lookup table mapping key sequences to semantic actions `A`.
///
/// Supports multi-key chords (e.g. `g g`) via [`super::ChordState`], layered user overrides with
/// automatic conflict eviction, unbinding via empty lists (`[]`), and reverse lookup for help bars
/// and modals.
#[derive(Debug, Clone)]
pub struct Keymap<A> {
    bindings: BTreeMap<A, Vec<KeySeq>>,
}

impl<A> Default for Keymap<A> {
    fn default() -> Self {
        Self {
            bindings: BTreeMap::new(),
        }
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
    }

    /// Evaluates `candidate` against this table without mutating any state.
    #[must_use]
    pub fn probe(&self, candidate: &[KeyInput]) -> LayerMatch<A> {
        self.probe_filtered(candidate, |_| true)
    }

    /// Evaluates `candidate` against only the actions satisfying `pred`, checking both exact
    /// matches and strict chord prefixes within that subset.
    #[must_use]
    pub fn probe_filtered(
        &self,
        candidate: &[KeyInput],
        mut pred: impl FnMut(&A) -> bool,
    ) -> LayerMatch<A> {
        let mut is_prefix = false;
        for (&action, seqs) in &self.bindings {
            if !pred(&action) {
                continue;
            }
            for seq in seqs {
                let slice = seq.as_slice();
                if slice == candidate {
                    return LayerMatch::Exact(action);
                }
                if slice.len() > candidate.len() && slice.starts_with(candidate) {
                    is_prefix = true;
                }
            }
        }
        if is_prefix {
            LayerMatch::Prefix
        } else {
            LayerMatch::None
        }
    }

    /// Returns the action bound to `candidate` when an exact sequence match exists.
    #[must_use]
    pub fn find_exact_match(&self, candidate: &[KeyInput]) -> Option<A> {
        self.bindings.iter().find_map(|(&action, seqs)| {
            seqs.iter()
                .any(|seq| seq.as_slice() == candidate)
                .then_some(action)
        })
    }

    /// Returns `true` when `candidate` is a strict prefix of at least one bound multi-key chord.
    #[must_use]
    pub fn has_strict_prefix(&self, candidate: &[KeyInput]) -> bool {
        self.bindings.values().flatten().any(|seq| {
            let slice = seq.as_slice();
            slice.len() > candidate.len() && slice.starts_with(candidate)
        })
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
