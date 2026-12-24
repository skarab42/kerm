use std::path::Path;

use super::{check_boundaries, is_internal_dep_allowed, validate_workspace};
use crate::metadata::{
    DepKindInfo, Dependency, Layer, Metadata, NodeDep, Package, Resolve, ResolveNode,
    classify_layer,
};

fn pkg(id: &str, name: &str, rel_manifest: &str, deps: &[&str]) -> Package {
    Package {
        id: id.to_owned(),
        name: name.to_owned(),
        manifest_path: format!("/ws/{rel_manifest}"),
        dependencies: deps
            .iter()
            .map(|dep| Dependency {
                name: (*dep).to_owned(),
            })
            .collect(),
    }
}

fn node(id: &str, deps: &[(&str, Option<&str>)]) -> ResolveNode {
    ResolveNode {
        id: id.to_owned(),
        deps: deps
            .iter()
            .map(|(dep_id, kind)| NodeDep {
                pkg: (*dep_id).to_owned(),
                dep_kinds: vec![DepKindInfo {
                    kind: kind.map(str::to_owned),
                }],
            })
            .collect(),
    }
}

fn metadata_with(members: &[&str], packages: Vec<Package>, nodes: Vec<ResolveNode>) -> Metadata {
    Metadata {
        workspace_root: "/ws".to_owned(),
        workspace_members: members.iter().map(|m| (*m).to_owned()).collect(),
        packages,
        resolve: Resolve { nodes },
    }
}

#[test]
fn workspace_respects_four_layer_boundaries() -> Result<(), String> {
    check_boundaries()
}

#[test]
fn classifies_layers_and_rejects_invalid_locations() {
    let root = Path::new("/ws");
    assert_eq!(
        classify_layer(root, Path::new("/ws/xtask/Cargo.toml"), "xtask"),
        Ok(Layer::Tooling)
    );
    assert_eq!(
        classify_layer(
            root,
            Path::new("/ws/tools/kerm-chat-mock/Cargo.toml"),
            "kerm-chat-mock"
        ),
        Ok(Layer::DevTool)
    );
    assert!(!Layer::DevTool.is_product());
    assert!(!Layer::Tooling.is_product());
    assert!(Layer::App.is_product());
    assert!(classify_layer(root, Path::new("/ws/xtask/Cargo.toml"), "other").is_err());
    assert!(classify_layer(root, Path::new("/ws/tools/Cargo.toml"), "tools").is_err());
    assert!(classify_layer(root, Path::new("/ws/crates/misc/foo/Cargo.toml"), "foo").is_err());
    assert!(classify_layer(root, Path::new("/ws/other/foo/Cargo.toml"), "foo").is_err());
    assert!(classify_layer(root, Path::new("/ws/crates/services/bad/Cargo.toml"), "bad").is_err());
    assert!(
        classify_layer(
            root,
            Path::new("/ws/crates/services/kerm-chat/Cargo.toml"),
            "kerm-chat"
        )
        .is_err()
    );
}

#[test]
fn rejects_forbidden_internal_dependency_directions() {
    let chat = Layer::Service("chat".to_owned());
    let meet = Layer::Service("meet".to_owned());
    let cases = [
        ("kerm-core", &Layer::Core, &Layer::Core, false),
        ("kerm-app", &Layer::Core, &Layer::Ui, false),
        ("kerm-app", &Layer::Core, &chat, false),
        ("kerm-app", &Layer::Core, &Layer::App, false),
        ("kerm-chat-core", &chat, &meet, false),
        ("kerm-chat-core", &chat, &Layer::Ui, false),
        ("kerm-chat-core", &chat, &Layer::App, false),
        ("kerm-tui", &Layer::Ui, &chat, false),
        ("kerm-tui", &Layer::Ui, &Layer::App, false),
        ("kerm-chat", &Layer::App, &Layer::App, false),
        ("xtask", &Layer::Tooling, &Layer::Core, false),
        ("xtask", &Layer::Tooling, &chat, false),
        ("xtask", &Layer::Tooling, &Layer::Ui, false),
        ("xtask", &Layer::Tooling, &Layer::App, false),
        ("kerm-app", &Layer::Core, &Layer::Tooling, false),
        ("kerm-chat-core", &chat, &Layer::Tooling, false),
        ("kerm-tui", &Layer::Ui, &Layer::Tooling, false),
        ("kerm-chat", &Layer::App, &Layer::Tooling, false),
        ("kerm-app", &Layer::Core, &Layer::DevTool, false),
        ("kerm-chat-core", &chat, &Layer::DevTool, false),
        ("kerm-tui", &Layer::Ui, &Layer::DevTool, false),
        ("kerm-chat", &Layer::App, &Layer::DevTool, false),
        ("xtask", &Layer::Tooling, &Layer::DevTool, false),
        ("kerm-chat-mock", &Layer::DevTool, &Layer::App, false),
        ("kerm-chat-mock", &Layer::DevTool, &Layer::DevTool, false),
        ("kerm-chat-mock", &Layer::DevTool, &Layer::Tooling, false),
        ("kerm-chat-mock", &Layer::DevTool, &Layer::Core, true),
        ("kerm-chat-mock", &Layer::DevTool, &chat, true),
        ("kerm-chat-mock", &Layer::DevTool, &Layer::Ui, true),
        ("kerm-app", &Layer::Core, &Layer::Core, true),
        ("kerm-chat-core", &chat, &chat, true),
        ("kerm-tui", &Layer::Ui, &Layer::Core, true),
        ("kerm-chat", &Layer::App, &Layer::Ui, true),
    ];

    for (from_name, from_layer, to_layer, allowed) in cases {
        assert_eq!(
            is_internal_dep_allowed(from_name, from_layer, to_layer),
            allowed,
            "{from_name} ({from_layer:?}) -> {to_layer:?}"
        );
    }
}

fn assert_transitive_ban(
    crate_name: &str,
    rel_manifest: &str,
    edge_kind: Option<&str>,
    banned_crate: &str,
) {
    let meta = metadata_with(
        &["id-member"],
        vec![
            pkg("id-member", crate_name, rel_manifest, &["helper"]),
            pkg("id-helper", "helper", "vendor/helper/Cargo.toml", &[]),
            pkg("id-banned", banned_crate, "vendor/banned/Cargo.toml", &[]),
        ],
        vec![
            node("id-member", &[("id-helper", edge_kind)]),
            node("id-helper", &[("id-banned", None)]),
        ],
    );
    let violations = validate_workspace(&meta);
    assert!(
        violations
            .iter()
            .any(|v| v.contains(crate_name) && v.contains(banned_crate)),
        "expected `{crate_name}` -> `{banned_crate}` violation, got {violations:?}"
    );
}

#[test]
fn rejects_banned_transitive_external_dependencies() {
    assert_transitive_ban(
        "kerm-core",
        "crates/core/kerm-core/Cargo.toml",
        None,
        "jiff",
    );
    assert_transitive_ban(
        "kerm-app",
        "crates/core/kerm-app/Cargo.toml",
        None,
        "ratatui",
    );
    assert_transitive_ban(
        "kerm-chat-core",
        "crates/services/kerm-chat-core/Cargo.toml",
        Some("build"),
        "ratatui",
    );
    assert_transitive_ban(
        "kerm-tui",
        "crates/ui/kerm-tui/Cargo.toml",
        None,
        "rust-i18n",
    );
}

#[test]
fn rejects_kerm_core_depending_on_kerm_app() {
    let meta = metadata_with(
        &["id-core", "id-app"],
        vec![
            pkg(
                "id-core",
                "kerm-core",
                "crates/core/kerm-core/Cargo.toml",
                &["kerm-app"],
            ),
            pkg("id-app", "kerm-app", "crates/core/kerm-app/Cargo.toml", &[]),
        ],
        vec![node("id-core", &[("id-app", None)]), node("id-app", &[])],
    );

    let violations = validate_workspace(&meta);
    assert!(
        violations
            .iter()
            .any(|v| v.contains("`kerm-core`") && v.contains("`kerm-app`"))
    );
}

#[test]
fn enforces_xtask_mutual_isolation() {
    let xtask_depends_on_core = metadata_with(
        &["id-xtask", "id-core"],
        vec![
            pkg("id-xtask", "xtask", "xtask/Cargo.toml", &["kerm-core"]),
            pkg(
                "id-core",
                "kerm-core",
                "crates/core/kerm-core/Cargo.toml",
                &[],
            ),
        ],
        vec![node("id-xtask", &[("id-core", None)]), node("id-core", &[])],
    );
    let violations = validate_workspace(&xtask_depends_on_core);
    assert!(
        violations
            .iter()
            .any(|v| v.contains("`xtask`") && v.contains("`kerm-core`")),
        "expected xtask -> kerm-core violation, got {violations:?}"
    );

    let app_dev_depends_on_xtask = metadata_with(
        &["id-chat", "id-xtask"],
        vec![
            pkg(
                "id-chat",
                "kerm-chat",
                "crates/apps/kerm-chat/Cargo.toml",
                &["xtask"],
            ),
            pkg("id-xtask", "xtask", "xtask/Cargo.toml", &[]),
        ],
        vec![
            node("id-chat", &[("id-xtask", Some("dev"))]),
            node("id-xtask", &[]),
        ],
    );
    let violations = validate_workspace(&app_dev_depends_on_xtask);
    assert!(
        violations
            .iter()
            .any(|v| v.contains("`kerm-chat`") && v.contains("`xtask`")),
        "expected kerm-chat -> xtask violation, got {violations:?}"
    );
}

#[test]
fn enforces_dev_dependency_ban_contract() {
    let direct_dev = metadata_with(
        &["id-core"],
        vec![
            pkg(
                "id-core",
                "kerm-core",
                "crates/core/kerm-core/Cargo.toml",
                &["ratatui"],
            ),
            pkg("id-ratatui", "ratatui", "vendor/ratatui/Cargo.toml", &[]),
        ],
        vec![node("id-core", &[("id-ratatui", Some("dev"))])],
    );
    let direct_violations = validate_workspace(&direct_dev);
    assert!(
        direct_violations
            .iter()
            .any(|v| v.contains("`kerm-core`") && v.contains("`ratatui`")),
        "expected direct dev-dep ban violation, got {direct_violations:?}"
    );

    let transitive_dev = metadata_with(
        &["id-core"],
        vec![
            pkg(
                "id-core",
                "kerm-core",
                "crates/core/kerm-core/Cargo.toml",
                &["dev-helper"],
            ),
            pkg(
                "id-helper",
                "dev-helper",
                "vendor/dev-helper/Cargo.toml",
                &[],
            ),
            pkg("id-ratatui", "ratatui", "vendor/ratatui/Cargo.toml", &[]),
        ],
        vec![
            node("id-core", &[("id-helper", Some("dev"))]),
            node("id-helper", &[("id-ratatui", None)]),
        ],
    );
    let transitive_violations = validate_workspace(&transitive_dev);
    assert!(
        transitive_violations.is_empty(),
        "expected transitive dep behind dev edge to be allowed, got {transitive_violations:?}"
    );
}

#[test]
fn allows_dev_tool_depending_on_service_crate() {
    let allowed = metadata_with(
        &["id-mock", "id-api"],
        vec![
            pkg(
                "id-mock",
                "kerm-chat-mock",
                "tools/kerm-chat-mock/Cargo.toml",
                &["kerm-chat-api"],
            ),
            pkg(
                "id-api",
                "kerm-chat-api",
                "crates/services/kerm-chat-api/Cargo.toml",
                &[],
            ),
        ],
        vec![node("id-mock", &[("id-api", None)]), node("id-api", &[])],
    );
    let violations = validate_workspace(&allowed);
    assert!(
        violations.is_empty(),
        "expected dev tool -> service dep to be allowed, got {violations:?}"
    );
}

#[test]
fn rejects_product_or_xtask_depending_on_dev_tool() {
    let product_depends_on_dev_tool = metadata_with(
        &["id-chat", "id-mock"],
        vec![
            pkg(
                "id-chat",
                "kerm-chat",
                "crates/apps/kerm-chat/Cargo.toml",
                &["kerm-chat-mock"],
            ),
            pkg(
                "id-mock",
                "kerm-chat-mock",
                "tools/kerm-chat-mock/Cargo.toml",
                &[],
            ),
        ],
        vec![node("id-chat", &[("id-mock", None)]), node("id-mock", &[])],
    );
    let violations = validate_workspace(&product_depends_on_dev_tool);
    assert!(
        violations
            .iter()
            .any(|v| v.contains("`kerm-chat`") && v.contains("`kerm-chat-mock`")),
        "expected kerm-chat -> kerm-chat-mock violation, got {violations:?}"
    );

    let xtask_depends_on_dev_tool = metadata_with(
        &["id-xtask", "id-mock"],
        vec![
            pkg("id-xtask", "xtask", "xtask/Cargo.toml", &["kerm-chat-mock"]),
            pkg(
                "id-mock",
                "kerm-chat-mock",
                "tools/kerm-chat-mock/Cargo.toml",
                &[],
            ),
        ],
        vec![node("id-xtask", &[("id-mock", None)]), node("id-mock", &[])],
    );
    let violations = validate_workspace(&xtask_depends_on_dev_tool);
    assert!(
        violations
            .iter()
            .any(|v| v.contains("`xtask`") && v.contains("`kerm-chat-mock`")),
        "expected xtask -> kerm-chat-mock violation, got {violations:?}"
    );
}
