//! CLI override validation helper shared by `kerm-tui` registries (`ThemeRegistry`, `KeymapRegistry`).

pub(crate) use kerm_app::custom_file::{
    NamedEntry, RawCustomCommandArg, collect_sorted_toml_paths, entry_names, find_named,
    join_entry_names, normalize_custom_name, parse_custom_command_arg, read_custom_toml_entry,
    resolve_existing_toml_file, validated_custom_name, write_new_toml_file,
};
use tracing::warn;

/// Canonicalizes a CLI `--theme` / `--keymap` override against `entries`, or warns and clears it.
pub(crate) fn validate_cli_named<E: NamedEntry>(
    entries: &[E],
    cli_value: &mut Option<String>,
    flag: &str,
) {
    if let Some(raw) = cli_value.as_deref() {
        if let Some(entry) = find_named(entries, raw) {
            *cli_value = Some(entry.entry_name().to_owned());
        } else {
            warn!(
                flag,
                value = raw,
                available = %join_entry_names(entries),
                "unknown CLI value; ignoring override"
            );
            *cli_value = None;
        }
    }
}
