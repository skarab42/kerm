//! Terminal (`termina`) key-event adapter over [`kerm_app::keymap`].
//!
//! All UI-agnostic keymap logic (key parsing, formatting, lookup tables, multi-key chord state,
//! built-in presets, custom `.toml` registry, scaffolds, and non-destructive updater) lives in
//! [`kerm_app::keymap`]. This module re-exports those primitives alongside thin
//! [`termina::event::KeyEvent`] dispatch helpers for TUI apps.

mod input;

use std::{fmt::Debug, hash::Hash};

pub use kerm_app::{
    define_scaffold_sections,
    keymap::{
        ChordState, CommonComposerAction, CommonGlobalAction, CommonKeymap, CommonModalAction,
        CommonNavAction, DispatchOutcome, Key, KeyInput, KeyMods, KeySeq, KeySpec, Keymap,
        KeymapBanner, KeymapCommandArg, KeymapEntry, KeymapFile, KeymapFileOutcome, KeymapPreset,
        KeymapRegistry, KeymapScaffoldEntry, KeymapScaffoldSection, KeymapTargetError, LayerMatch,
        ParseKeyError, ScaffoldAction, TwoLayerAction, apply_keymap_file_outcome,
        build_scaffold_section, chord, common_composer_defaults, common_global_defaults,
        common_modal_defaults, common_nav_defaults, common_scaffold_sections,
        create_and_open_keymap_file, create_keymap_file, file, format, format_key_input,
        format_key_input_toml, format_key_inputs, format_key_seq, format_key_seq_toml, keys,
        lifecycle, normalize_custom_keymap_name, open_existing_keymap_file, parse_key_seq,
        parse_keymap_command_arg, preset, registry, render_keymap_scaffold,
        resolve_keymap_custom_target, scaffold, table, update, update_keymap_file,
    },
};
use termina::event::KeyEvent;

pub use self::input::key_event_to_input;

/// Trait alias for semantic action types supported by [`Keymap`] and [`ChordEventExt`].
pub trait KeymapAction: Copy + Eq + Ord + Hash + Debug {}

impl<T: Copy + Eq + Ord + Hash + Debug> KeymapAction for T {}

/// Two-layer action outcome for [`CommonKeymapEventExt::dispatch_modal_nav_key`].
pub type ModalNavAction = TwoLayerAction<CommonModalAction, CommonNavAction>;

/// Extension methods dispatching [`termina::event::KeyEvent`] values through [`ChordState`].
pub trait ChordEventExt {
    /// Evaluates `key` against an arbitrary stack of keymap layers with configurable abort
    /// behavior on [`LayerMatch::None`].
    fn dispatch_key_layers_with<R>(
        &mut self,
        key: KeyEvent,
        abort_on_miss: bool,
        resolve: impl FnMut(&[KeyInput]) -> LayerMatch<R>,
    ) -> DispatchOutcome<R>;

    /// Evaluates `key` against an arbitrary stack of keymap layers in a single atomic pass.
    fn dispatch_key_layers<R>(
        &mut self,
        key: KeyEvent,
        resolve: impl FnMut(&[KeyInput]) -> LayerMatch<R>,
    ) -> DispatchOutcome<R> {
        self.dispatch_key_layers_with(key, true, resolve)
    }

    /// Dispatches `key` against a single [`Keymap`].
    fn dispatch_key<A: KeymapAction>(
        &mut self,
        map: &Keymap<A>,
        key: KeyEvent,
    ) -> DispatchOutcome<A> {
        self.dispatch_key_layers(key, |seq| map.probe(seq))
    }

    /// Dispatches `key` across two prioritized [`Keymap`] tables using a custom `probe_first`
    /// strategy (such as [`Keymap::probe_filtered`]) for the first table.
    fn dispatch_key_pair_probe<A: KeymapAction, B: KeymapAction>(
        &mut self,
        first: &Keymap<A>,
        second: &Keymap<B>,
        key: KeyEvent,
        mut probe_first: impl FnMut(&Keymap<A>, &[KeyInput]) -> LayerMatch<A>,
    ) -> DispatchOutcome<TwoLayerAction<A, B>> {
        self.dispatch_key_layers(key, |seq| {
            probe_first(first, seq)
                .map(TwoLayerAction::First)
                .or_else(|| second.probe(seq).map(TwoLayerAction::Second))
        })
    }

    /// Dispatches `key` across two prioritized [`Keymap`] tables in a single atomic pass.
    fn dispatch_key_pair<A: KeymapAction, B: KeymapAction>(
        &mut self,
        first: &Keymap<A>,
        second: &Keymap<B>,
        key: KeyEvent,
    ) -> DispatchOutcome<TwoLayerAction<A, B>> {
        self.dispatch_key_pair_probe(first, second, key, Keymap::probe)
    }

    /// Dispatches `key` across two prioritized [`Keymap`] tables, keeping only exact matches from
    /// `first` that satisfy `first_filter` (while preserving strict chord prefixes in `first`).
    fn dispatch_key_pair_filtered<A: KeymapAction, B: KeymapAction>(
        &mut self,
        first: &Keymap<A>,
        mut first_filter: impl FnMut(&A) -> bool,
        second: &Keymap<B>,
        key: KeyEvent,
    ) -> DispatchOutcome<TwoLayerAction<A, B>> {
        self.dispatch_key_pair_probe(first, second, key, |map, seq| {
            map.probe(seq).filter_exact(&mut first_filter)
        })
    }
}

impl ChordEventExt for ChordState {
    fn dispatch_key_layers_with<R>(
        &mut self,
        key: KeyEvent,
        abort_on_miss: bool,
        resolve: impl FnMut(&[KeyInput]) -> LayerMatch<R>,
    ) -> DispatchOutcome<R> {
        self.dispatch_layers_with(key_event_to_input(key), abort_on_miss, resolve)
    }
}

/// Extension methods dispatching [`termina::event::KeyEvent`] values through [`CommonKeymap`].
pub trait CommonKeymapEventExt {
    /// Dispatches `key` across `[common.modal]` (`Toggle`) then `[common.nav]` in a single pass.
    fn dispatch_modal_nav_key(&mut self, key: KeyEvent) -> DispatchOutcome<ModalNavAction>;
}

impl CommonKeymapEventExt for CommonKeymap {
    fn dispatch_modal_nav_key(&mut self, key: KeyEvent) -> DispatchOutcome<ModalNavAction> {
        self.dispatch_modal_nav(key_event_to_input(key))
    }
}
