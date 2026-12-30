//! Centralized multi-key chord state and single-pass multi-layer keymap dispatcher.

use std::{fmt::Debug, hash::Hash};

use super::{
    format::format_key_inputs,
    keys::{Key, KeyInput},
    table::Keymap,
};

/// Result of dispatching a [`KeyInput`] through [`ChordState`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DispatchOutcome<A> {
    /// Complete match against a bound key sequence; any pending chord was cleared.
    Matched(A),
    /// Partial prefix of a multi-key chord (carries the formatted prefix, e.g. `"g"`).
    Pending(String),
    /// A pending chord was active and either `Esc` cancelled it or an unmatched key aborted it.
    ///
    /// Pending state has been cleared. Callers **must** consume the key and never fall through
    /// to lower-priority handlers or text inputs.
    Aborted,
    /// No chord was pending and the key event matched nothing (or was a non-press/modifier key).
    Unmatched,
}

/// Pure evaluation result of probing a single [`Keymap`] layer against a candidate key sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerMatch<A> {
    /// Candidate exactly matched an action in this layer.
    Exact(A),
    /// Candidate is a strict prefix of at least one multi-key chord in this layer.
    Prefix,
    /// Candidate neither matched nor prefixed any binding in this layer.
    None,
}

impl<A> LayerMatch<A> {
    /// Maps the matched action `A` to `B`, preserving [`Self::Prefix`] and [`Self::None`].
    #[must_use]
    pub fn map<B>(self, f: impl FnOnce(A) -> B) -> LayerMatch<B> {
        match self {
            Self::Exact(action) => LayerMatch::Exact(f(action)),
            Self::Prefix => LayerMatch::Prefix,
            Self::None => LayerMatch::None,
        }
    }

    /// Keeps [`Self::Exact`] only when `pred` holds, converting non-matching exact hits to
    /// [`Self::None`] while preserving [`Self::Prefix`] and [`Self::None`].
    #[must_use]
    pub fn filter_exact(self, pred: impl FnOnce(&A) -> bool) -> Self {
        match self {
            Self::Exact(action) if pred(&action) => Self::Exact(action),
            Self::Exact(_) | Self::None => Self::None,
            Self::Prefix => Self::Prefix,
        }
    }

    /// Evaluates `fallback` only when this layer returned [`Self::None`].
    #[must_use]
    pub fn or_else(self, fallback: impl FnOnce() -> Self) -> Self {
        match self {
            Self::None => fallback(),
            other => other,
        }
    }
}

/// Result of dispatching a [`KeyInput`] across two prioritized [`Keymap`] layers via
/// [`ChordState::dispatch_pair`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TwoLayerAction<A, B> {
    /// Matched the higher-priority first table.
    First(A),
    /// Matched the lower-priority second table.
    Second(B),
}

/// Single centralized multi-key chord buffer shared across all keymap tables in an application.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChordState {
    pending: Vec<KeyInput>,
}

impl ChordState {
    /// Returns `true` when a multi-key chord prefix is currently pending.
    #[must_use]
    pub const fn is_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Returns the formatted pending chord prefix (e.g. `"g"`), if any.
    #[must_use]
    pub fn pending_prefix(&self) -> Option<String> {
        (!self.pending.is_empty()).then(|| format_key_inputs(&self.pending))
    }

    /// Clears any in-progress multi-key chord state.
    pub fn reset(&mut self) {
        self.pending.clear();
    }

    /// Dispatches `input` against a single [`Keymap`].
    pub fn dispatch_one<A: Copy + Eq + Ord + Hash + Debug>(
        &mut self,
        map: &Keymap<A>,
        input: impl Into<Option<KeyInput>>,
    ) -> DispatchOutcome<A> {
        self.dispatch_layers(input, |seq| map.probe(seq))
    }

    /// Dispatches `input` across two prioritized [`Keymap`] tables in a single atomic pass.
    pub fn dispatch_pair<A: Copy + Eq + Ord + Hash + Debug, B: Copy + Eq + Ord + Hash + Debug>(
        &mut self,
        first: &Keymap<A>,
        second: &Keymap<B>,
        input: impl Into<Option<KeyInput>>,
    ) -> DispatchOutcome<TwoLayerAction<A, B>> {
        self.dispatch_pair_probe(first, second, input, Keymap::probe)
    }

    /// Dispatches `input` across two prioritized [`Keymap`] tables in a single atomic pass, keeping
    /// only exact matches from `first` that satisfy `first_filter` (while preserving strict chord
    /// prefixes in `first`).
    pub fn dispatch_pair_filtered<
        A: Copy + Eq + Ord + Hash + Debug,
        B: Copy + Eq + Ord + Hash + Debug,
    >(
        &mut self,
        first: &Keymap<A>,
        mut first_filter: impl FnMut(&A) -> bool,
        second: &Keymap<B>,
        input: impl Into<Option<KeyInput>>,
    ) -> DispatchOutcome<TwoLayerAction<A, B>> {
        self.dispatch_pair_probe(first, second, input, |map, seq| {
            map.probe(seq).filter_exact(&mut first_filter)
        })
    }

    /// Dispatches `input` across two prioritized [`Keymap`] tables using a custom `probe_first`
    /// strategy (such as [`Keymap::probe_filtered`]) for the first table.
    pub fn dispatch_pair_probe<
        A: Copy + Eq + Ord + Hash + Debug,
        B: Copy + Eq + Ord + Hash + Debug,
    >(
        &mut self,
        first: &Keymap<A>,
        second: &Keymap<B>,
        input: impl Into<Option<KeyInput>>,
        mut probe_first: impl FnMut(&Keymap<A>, &[KeyInput]) -> LayerMatch<A>,
    ) -> DispatchOutcome<TwoLayerAction<A, B>> {
        self.dispatch_layers(input, |seq| {
            probe_first(first, seq)
                .map(TwoLayerAction::First)
                .or_else(|| second.probe(seq).map(TwoLayerAction::Second))
        })
    }

    /// Evaluates `input` against an arbitrary stack of keymap layers in a single atomic pass.
    ///
    /// 1. `None` inputs (non-press / modifier-only events) return [`DispatchOutcome::Unmatched`]
    ///    without disturbing any active pending chord.
    /// 2. Pressing `Esc` while a chord is pending clears pending state and returns
    ///    [`DispatchOutcome::Aborted`].
    /// 3. Builds `candidate = [pending..., input]` and invokes `resolve(&candidate)`:
    ///    - [`LayerMatch::Exact`] clears pending and returns [`DispatchOutcome::Matched`].
    ///    - [`LayerMatch::Prefix`] appends `input` and returns [`DispatchOutcome::Pending`].
    ///    - [`LayerMatch::None`] clears pending and returns [`DispatchOutcome::Aborted`] if a
    ///      chord was pending, or [`DispatchOutcome::Unmatched`] otherwise.
    pub fn dispatch_layers<R>(
        &mut self,
        input: impl Into<Option<KeyInput>>,
        resolve: impl FnMut(&[KeyInput]) -> LayerMatch<R>,
    ) -> DispatchOutcome<R> {
        self.dispatch_layers_with(input, true, resolve)
    }

    /// Like [`Self::dispatch_layers`], with configurable abort behavior on [`LayerMatch::None`].
    ///
    /// Pass `abort_on_miss = false` for higher-priority pass-through layers (such as
    /// `[common.global]` or `[chat.global]`) so an unmatched key preserves pending state for the
    /// downstream context to complete or abort. Pressing `Esc` while pending still cancels
    /// immediately and returns [`DispatchOutcome::Aborted`].
    pub fn dispatch_layers_with<R>(
        &mut self,
        input: impl Into<Option<KeyInput>>,
        abort_on_miss: bool,
        mut resolve: impl FnMut(&[KeyInput]) -> LayerMatch<R>,
    ) -> DispatchOutcome<R> {
        let Some(input) = input.into() else {
            return DispatchOutcome::Unmatched;
        };
        if !self.pending.is_empty() && input == KeyInput::from(Key::Esc) {
            self.pending.clear();
            return DispatchOutcome::Aborted;
        }
        let mut candidate = Vec::with_capacity(self.pending.len() + 1);
        candidate.extend_from_slice(&self.pending);
        candidate.push(input);
        match resolve(&candidate) {
            LayerMatch::Exact(action) => {
                self.pending.clear();
                DispatchOutcome::Matched(action)
            }
            LayerMatch::Prefix => {
                self.pending.push(input);
                DispatchOutcome::Pending(format_key_inputs(&self.pending))
            }
            LayerMatch::None if abort_on_miss && !self.pending.is_empty() => {
                self.pending.clear();
                DispatchOutcome::Aborted
            }
            LayerMatch::None => DispatchOutcome::Unmatched,
        }
    }
}
