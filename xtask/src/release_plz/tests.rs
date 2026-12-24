use super::{check_release_plz, validate_release_plz};
use crate::metadata::{Metadata, Package, Resolve};

fn member_pkg(id: &str, name: &str, rel_manifest: &str) -> Package {
    Package {
        id: id.to_owned(),
        name: name.to_owned(),
        manifest_path: format!("/ws/{rel_manifest}"),
        dependencies: Vec::new(),
    }
}

fn sample_metadata() -> Metadata {
    Metadata {
        workspace_root: "/ws".to_owned(),
        workspace_members: vec![
            "id-core".to_owned(),
            "id-tui".to_owned(),
            "id-chat".to_owned(),
            "id-xtask".to_owned(),
        ],
        packages: vec![
            member_pkg("id-core", "kerm-core", "crates/core/kerm-core/Cargo.toml"),
            member_pkg("id-tui", "kerm-tui", "crates/ui/kerm-tui/Cargo.toml"),
            member_pkg("id-chat", "kerm-chat", "crates/apps/kerm-chat/Cargo.toml"),
            member_pkg("id-xtask", "xtask", "xtask/Cargo.toml"),
        ],
        resolve: Resolve { nodes: Vec::new() },
    }
}

#[test]
fn release_plz_config_matches_workspace() -> Result<(), String> {
    check_release_plz()
}

#[test]
fn accepts_valid_release_plz_config() {
    let config = r#"
[[package]]
name = "kerm-chat"
release = true
changelog_include = ["kerm-core", "kerm-tui"]
version_group = "kerm"

[[package]]
name = "kerm-core"
version_group = "kerm"

[[package]]
name = "kerm-tui"
version_group = "kerm"

[[package]]
name = "xtask"
release = false
git_tag_name = "xtask-v{{ version }}"
"#;

    let violations = validate_release_plz(&sample_metadata(), config);
    assert!(
        violations.is_empty(),
        "expected no violations, got {violations:?}"
    );
}

#[test]
fn accepts_package_template_git_tag_name_for_tooling() {
    let config = r#"
[[package]]
name = "kerm-chat"
release = true
changelog_include = ["kerm-core", "kerm-tui"]
version_group = "kerm"

[[package]]
name = "kerm-core"
version_group = "kerm"

[[package]]
name = "kerm-tui"
version_group = "kerm"

[[package]]
name = "xtask"
release = false
git_tag_name = "{{ package }}-v{{ version }}"
"#;

    let violations = validate_release_plz(&sample_metadata(), config);
    assert!(
        violations.is_empty(),
        "expected no violations, got {violations:?}"
    );
}

#[test]
fn rejects_missing_xtask_exclusion_block() {
    let config = r#"
[[package]]
name = "kerm-chat"
release = true
changelog_include = ["kerm-core", "kerm-tui"]
version_group = "kerm"

[[package]]
name = "kerm-core"
version_group = "kerm"

[[package]]
name = "kerm-tui"
version_group = "kerm"
"#;

    let violations = validate_release_plz(&sample_metadata(), config);
    assert!(
        violations
            .iter()
            .any(|v| v.contains("tooling crate `xtask` is missing an explicit `release = false`")),
        "expected missing xtask exclusion violation, got {violations:?}"
    );
}

#[test]
fn rejects_xtask_missing_release_and_tag() {
    let config = r#"
[[package]]
name = "kerm-chat"
release = true
changelog_include = ["kerm-core", "kerm-tui"]
version_group = "kerm"

[[package]]
name = "kerm-core"
version_group = "kerm"

[[package]]
name = "kerm-tui"
version_group = "kerm"

[[package]]
name = "xtask"
version_group = "kerm"
changelog_include = ["kerm-core"]
"#;

    let violations = validate_release_plz(&sample_metadata(), config);
    assert!(
        violations
            .iter()
            .any(|v| v.contains("tooling crate `xtask` must set `release = false`")),
        "expected missing release = false violation, got {violations:?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.contains("tooling crate `xtask` must not set `version_group`")),
        "expected xtask version_group violation, got {violations:?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.contains("tooling crate `xtask` must not set `changelog_include`")),
        "expected xtask changelog_include violation, got {violations:?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.contains("tooling crate `xtask` must set `git_tag_name")),
        "expected missing xtask git_tag_name violation, got {violations:?}"
    );
}

#[test]
fn rejects_xtask_with_release_true_and_shared_tag() {
    let config = r#"
[[package]]
name = "kerm-chat"
release = true
changelog_include = ["kerm-core", "kerm-tui"]
version_group = "kerm"

[[package]]
name = "kerm-core"
version_group = "kerm"

[[package]]
name = "kerm-tui"
version_group = "kerm"

[[package]]
name = "xtask"
release = true
git_tag_name = "v{{ version }}"
"#;

    let violations = validate_release_plz(&sample_metadata(), config);
    assert!(
        violations
            .iter()
            .any(|v| v.contains("tooling crate `xtask` must set `release = false`")),
        "expected release = true violation for xtask, got {violations:?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.contains("tooling crate `xtask` must set `git_tag_name")),
        "expected wrong git_tag_name violation for xtask, got {violations:?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.contains("expected exactly one `release = true` anchor")),
        "expected multiple-anchor violation when xtask has release = true, got {violations:?}"
    );
}

#[test]
fn rejects_missing_package_and_missing_changelog_include() {
    let config = r#"
[[package]]
name = "kerm-chat"
release = true
changelog_include = ["kerm-core"]
version_group = "kerm"

[[package]]
name = "kerm-core"
version_group = "kerm"
"#;

    let violations = validate_release_plz(&sample_metadata(), config);
    assert!(
        violations
            .iter()
            .any(|v| v.contains("`kerm-tui`") && v.contains("missing a `[[package]]`")),
        "expected missing package violation, got {violations:?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.contains("`kerm-tui`") && v.contains("changelog_include")),
        "expected missing changelog_include violation, got {violations:?}"
    );
}

#[test]
fn rejects_wrong_or_missing_version_group() {
    let config = r#"
[[package]]
name = "kerm-chat"
release = true
changelog_include = ["kerm-core", "kerm-tui"]
version_group = "kerm"

[[package]]
name = "kerm-core"
version_group = "other"

[[package]]
name = "kerm-tui"
"#;

    let violations = validate_release_plz(&sample_metadata(), config);
    assert!(
        violations
            .iter()
            .any(|v| v.contains("`kerm-core`") && v.contains("version_group")),
        "expected wrong version_group violation, got {violations:?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.contains("`kerm-tui`") && v.contains("version_group")),
        "expected missing version_group violation, got {violations:?}"
    );
}

#[test]
fn rejects_stale_crate_and_xtask_in_release_plz() {
    let config = r#"
[[package]]
name = "kerm-chat"
release = true
changelog_include = ["kerm-core", "kerm-tui", "kerm-chat", "kerm-ghost", "xtask"]
version_group = "kerm"

[[package]]
name = "kerm-core"
version_group = "kerm"

[[package]]
name = "kerm-tui"
version_group = "kerm"

[[package]]
name = "kerm-ghost"
version_group = "kerm"

[[package]]
name = "xtask"
release = false
git_tag_name = "xtask-v{{ version }}"
"#;

    let violations = validate_release_plz(&sample_metadata(), config);
    assert!(
        violations
            .iter()
            .any(|v| v.contains("unknown/stale `[[package]]` entry `kerm-ghost`")),
        "expected stale package violation, got {violations:?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.contains("must not list itself in `changelog_include`")),
        "expected self-include violation, got {violations:?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.contains("unknown/stale `changelog_include` entry `kerm-ghost`")),
        "expected stale changelog_include violation, got {violations:?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.contains("tooling crate `xtask` must not appear in `changelog_include`")),
        "expected xtask changelog_include violation, got {violations:?}"
    );
}

#[test]
fn rejects_multiple_or_wrong_release_anchors() {
    let multiple = r#"
[[package]]
name = "kerm-chat"
release = true
changelog_include = ["kerm-core", "kerm-tui"]
version_group = "kerm"

[[package]]
name = "kerm-core"
release = true
version_group = "kerm"

[[package]]
name = "kerm-tui"
version_group = "kerm"
"#;

    let violations = validate_release_plz(&sample_metadata(), multiple);
    assert!(
        violations
            .iter()
            .any(|v| v.contains("expected exactly one `release = true` anchor")),
        "expected multiple-anchor violation, got {violations:?}"
    );

    let wrong_anchor = r#"
[[package]]
name = "kerm-chat"
version_group = "kerm"

[[package]]
name = "kerm-core"
release = true
changelog_include = ["kerm-chat", "kerm-tui"]
version_group = "kerm"

[[package]]
name = "kerm-tui"
version_group = "kerm"
"#;

    let violations = validate_release_plz(&sample_metadata(), wrong_anchor);
    assert!(
        violations
            .iter()
            .any(|v| v.contains("expected release anchor `kerm-chat`, found `kerm-core`")),
        "expected wrong-anchor violation, got {violations:?}"
    );
}

#[test]
fn rejects_duplicates_and_non_anchor_changelog_include() {
    let config = r#"
[[package]]
name = "kerm-chat"
release = true
changelog_include = ["kerm-core", "kerm-core", "kerm-tui"]
version_group = "kerm"

[[package]]
name = "kerm-core"
version_group = "kerm"
changelog_include = ["kerm-tui"]

[[package]]
name = "kerm-core"
version_group = "kerm"

[[package]]
name = "kerm-tui"
version_group = "kerm"
"#;

    let violations = validate_release_plz(&sample_metadata(), config);
    assert!(
        violations
            .iter()
            .any(|v| v.contains("duplicate `[[package]]` entry for `kerm-core`")),
        "expected duplicate package violation, got {violations:?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.contains("duplicate `changelog_include` entry `kerm-core`")),
        "expected duplicate changelog_include violation, got {violations:?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.contains("non-anchor package `kerm-core` must not set `changelog_include`")),
        "expected non-anchor changelog_include violation, got {violations:?}"
    );
}

fn sample_metadata_with_dev_tool() -> Metadata {
    let mut meta = sample_metadata();
    meta.workspace_members.push("id-mock".to_owned());
    meta.packages.push(member_pkg(
        "id-mock",
        "kerm-chat-mock",
        "tools/kerm-chat-mock/Cargo.toml",
    ));
    meta
}

#[test]
fn accepts_dev_tool_as_non_product_tooling() {
    let config = r#"
[[package]]
name = "kerm-chat"
release = true
changelog_include = ["kerm-core", "kerm-tui"]
version_group = "kerm"

[[package]]
name = "kerm-core"
version_group = "kerm"

[[package]]
name = "kerm-tui"
version_group = "kerm"

[[package]]
name = "xtask"
release = false
git_tag_name = "xtask-v{{ version }}"

[[package]]
name = "kerm-chat-mock"
release = false
git_tag_name = "{{ package }}-v{{ version }}"
"#;
    let violations = validate_release_plz(&sample_metadata_with_dev_tool(), config);
    assert!(
        violations.is_empty(),
        "expected no violations for valid dev tool config, got {violations:?}"
    );
}

#[test]
fn rejects_dev_tool_in_version_group_or_changelog_include() {
    let config = r#"
[[package]]
name = "kerm-chat"
release = true
changelog_include = ["kerm-core", "kerm-tui", "kerm-chat-mock"]
version_group = "kerm"

[[package]]
name = "kerm-core"
version_group = "kerm"

[[package]]
name = "kerm-tui"
version_group = "kerm"

[[package]]
name = "xtask"
release = false
git_tag_name = "xtask-v{{ version }}"

[[package]]
name = "kerm-chat-mock"
version_group = "kerm"
"#;
    let violations = validate_release_plz(&sample_metadata_with_dev_tool(), config);
    assert!(
        violations
            .iter()
            .any(|v| v.contains("tooling crate `kerm-chat-mock` must set `release = false`")),
        "expected release = false violation, got {violations:?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.contains("tooling crate `kerm-chat-mock` must not set `version_group`")),
        "expected version_group violation, got {violations:?}"
    );
    assert!(
        violations.iter().any(|v| {
            v.contains("tooling crate `kerm-chat-mock` must not appear in `changelog_include`")
        }),
        "expected changelog_include violation, got {violations:?}"
    );
}
