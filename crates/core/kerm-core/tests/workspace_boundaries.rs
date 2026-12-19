//! Mechanical enforcement of the four-layer workspace architecture.

use std::{
    collections::{BTreeSet, HashMap},
    path::{Component, Path, PathBuf},
    process::Command,
};

use serde::Deserialize;

const CORE_AND_SERVICE_BANNED: &[&str] = &[
    "clap",
    "crossterm",
    "keybinds",
    "ratatui",
    "ratatui-textarea",
    "rust-i18n",
    "tui-markdown",
];

const UI_BANNED: &[&str] = &["rust-i18n"];

const KERM_CORE_EXTRA_BANNED: &[&str] =
    &["arboard", "emojis", "jiff", "notify-rust", "nucleo-matcher"];

#[derive(Debug, Deserialize)]
struct Metadata {
    workspace_root: String,
    workspace_members: Vec<String>,
    packages: Vec<Package>,
    resolve: Resolve,
}

#[derive(Debug, Deserialize)]
struct Package {
    id: String,
    name: String,
    manifest_path: String,
    dependencies: Vec<Dependency>,
}

#[derive(Debug, Deserialize)]
struct Dependency {
    name: String,
}

#[derive(Debug, Deserialize)]
struct Resolve {
    nodes: Vec<ResolveNode>,
}

#[derive(Debug, Deserialize)]
struct ResolveNode {
    id: String,
    deps: Vec<NodeDep>,
}

#[derive(Debug, Deserialize)]
struct NodeDep {
    pkg: String,
    #[serde(default)]
    dep_kinds: Vec<DepKindInfo>,
}

#[derive(Debug, Deserialize)]
struct DepKindInfo {
    kind: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Layer {
    Core,
    Service(String),
    Ui,
    App,
}

fn workspace_root() -> Result<PathBuf, String> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .map(Path::to_path_buf)
        .ok_or_else(|| "failed to resolve workspace root from CARGO_MANIFEST_DIR".to_owned())
}

fn load_workspace_metadata() -> Result<Metadata, String> {
    let root = workspace_root()?;
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--format-version", "1", "--offline", "--locked"])
        .current_dir(&root)
        .output()
        .map_err(|err| format!("failed to run cargo metadata: {err}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "cargo metadata failed ({}): {stderr}",
            output.status
        ));
    }

    serde_json::from_slice(&output.stdout)
        .map_err(|err| format!("failed to parse cargo metadata JSON: {err}"))
}

fn parse_service_domain(crate_name: &str) -> Result<String, String> {
    let Some(without_prefix) = crate_name.strip_prefix("kerm-") else {
        return Err(format!(
            "service crate `{crate_name}` must follow `kerm-<domain>-*` naming"
        ));
    };
    let Some((domain, suffix)) = without_prefix.split_once('-') else {
        return Err(format!(
            "service crate `{crate_name}` must follow `kerm-<domain>-*` naming"
        ));
    };
    if domain.is_empty() || suffix.is_empty() {
        return Err(format!(
            "service crate `{crate_name}` must have non-empty domain and suffix"
        ));
    }
    Ok(domain.to_owned())
}

fn classify_member(
    workspace_root: &Path,
    manifest_path: &Path,
    crate_name: &str,
) -> Result<Layer, String> {
    let rel = manifest_path.strip_prefix(workspace_root).map_err(|_| {
        format!(
            "crate `{crate_name}` manifest `{}` is outside workspace root `{}`",
            manifest_path.display(),
            workspace_root.display()
        )
    })?;

    let parts: Vec<&str> = rel
        .components()
        .filter_map(|comp| match comp {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect();

    match parts.as_slice() {
        ["crates", "core", dir, "Cargo.toml"] if !dir.is_empty() => Ok(Layer::Core),
        ["crates", "services", dir, "Cargo.toml"] if !dir.is_empty() => {
            parse_service_domain(crate_name).map(Layer::Service)
        }
        ["crates", "ui", dir, "Cargo.toml"] if !dir.is_empty() => Ok(Layer::Ui),
        ["crates", "apps", dir, "Cargo.toml"] if !dir.is_empty() => Ok(Layer::App),
        _ => Err(format!(
            "crate `{crate_name}` at `{}` must live under `crates/{{core,services,ui,apps}}/*`",
            rel.display()
        )),
    }
}

fn is_internal_dep_allowed(from_name: &str, from_layer: &Layer, to_layer: &Layer) -> bool {
    if from_name == "kerm-core" {
        return false;
    }
    match (from_layer, to_layer) {
        (Layer::Core | Layer::Service(_) | Layer::Ui, Layer::Core)
        | (Layer::Ui, Layer::Ui)
        | (Layer::App, Layer::Core | Layer::Service(_) | Layer::Ui) => true,
        (Layer::Service(from_domain), Layer::Service(to_domain)) => from_domain == to_domain,
        _ => false,
    }
}

fn banned_external_crates(crate_name: &str, layer: &Layer) -> Vec<&'static str> {
    let mut banned = match layer {
        Layer::Core | Layer::Service(_) => CORE_AND_SERVICE_BANNED.to_vec(),
        Layer::Ui => UI_BANNED.to_vec(),
        Layer::App => Vec::new(),
    };
    if crate_name == "kerm-core" {
        banned.extend_from_slice(KERM_CORE_EXTRA_BANNED);
    }
    banned
}

fn is_normal_or_build_edge(dep: &NodeDep) -> bool {
    dep.dep_kinds.is_empty()
        || dep
            .dep_kinds
            .iter()
            .any(|info| info.kind.as_deref() != Some("dev"))
}

fn collect_transitive_deps<'a>(
    root_id: &'a str,
    nodes: &HashMap<&'a str, &'a ResolveNode>,
) -> BTreeSet<&'a str> {
    let mut visited = BTreeSet::new();
    let mut stack = vec![root_id];

    while let Some(current_id) = stack.pop() {
        let Some(node) = nodes.get(current_id) else {
            continue;
        };
        for dep in &node.deps {
            if is_normal_or_build_edge(dep) && visited.insert(dep.pkg.as_str()) {
                stack.push(dep.pkg.as_str());
            }
        }
    }

    visited.remove(root_id);
    visited
}

fn check_internal_deps(
    pkg: &Package,
    layer: &Layer,
    member_layers: &HashMap<&str, Layer>,
    violations: &mut Vec<String>,
) {
    for dep in &pkg.dependencies {
        let Some(target_layer) = member_layers.get(dep.name.as_str()) else {
            continue;
        };
        if !is_internal_dep_allowed(&pkg.name, layer, target_layer) {
            violations.push(format!(
                "forbidden internal dependency: `{}` ({layer:?}) -> `{}` ({target_layer:?})",
                pkg.name, dep.name
            ));
        }
    }
}

fn check_banned_external_deps(
    pkg: &Package,
    layer: &Layer,
    packages_by_id: &HashMap<&str, &Package>,
    nodes_by_id: &HashMap<&str, &ResolveNode>,
    violations: &mut Vec<String>,
) {
    let banned = banned_external_crates(&pkg.name, layer);
    if banned.is_empty() {
        return;
    }

    let mut dep_names: BTreeSet<&str> = collect_transitive_deps(&pkg.id, nodes_by_id)
        .into_iter()
        .filter_map(|id| packages_by_id.get(id).map(|p| p.name.as_str()))
        .collect();
    for dep in &pkg.dependencies {
        dep_names.insert(dep.name.as_str());
    }

    for forbidden in banned {
        if dep_names.contains(forbidden) {
            violations.push(format!(
                "forbidden external dependency: `{}` ({layer:?}) depends on `{forbidden}`",
                pkg.name
            ));
        }
    }
}

fn validate_workspace(metadata: &Metadata) -> Vec<String> {
    let packages_by_id: HashMap<&str, &Package> = metadata
        .packages
        .iter()
        .map(|pkg| (pkg.id.as_str(), pkg))
        .collect();
    let nodes_by_id: HashMap<&str, &ResolveNode> = metadata
        .resolve
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect();

    let ws_root = Path::new(&metadata.workspace_root);
    let mut violations = Vec::new();
    let mut member_layers: HashMap<&str, Layer> = HashMap::new();
    let mut member_pkgs: Vec<&Package> = Vec::new();

    for member_id in &metadata.workspace_members {
        let Some(pkg) = packages_by_id.get(member_id.as_str()).copied() else {
            violations.push(format!(
                "workspace member `{member_id}` missing from packages"
            ));
            continue;
        };
        match classify_member(ws_root, Path::new(&pkg.manifest_path), &pkg.name) {
            Ok(layer) => {
                member_layers.insert(&pkg.name, layer);
                member_pkgs.push(pkg);
            }
            Err(err) => violations.push(err),
        }
    }

    for pkg in member_pkgs {
        if let Some(layer) = member_layers.get(pkg.name.as_str()) {
            check_internal_deps(pkg, layer, &member_layers, &mut violations);
            check_banned_external_deps(pkg, layer, &packages_by_id, &nodes_by_id, &mut violations);
        }
    }

    violations
}

#[test]
fn workspace_respects_four_layer_boundaries() -> Result<(), String> {
    let metadata = load_workspace_metadata()?;
    let violations = validate_workspace(&metadata);
    if !violations.is_empty() {
        return Err(format!(
            "workspace boundary violations:\n- {}",
            violations.join("\n- ")
        ));
    }
    Ok(())
}

#[cfg(test)]
mod rule_unit_tests {
    use super::*;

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

    fn metadata_with(
        members: &[&str],
        packages: Vec<Package>,
        nodes: Vec<ResolveNode>,
    ) -> Metadata {
        Metadata {
            workspace_root: "/ws".to_owned(),
            workspace_members: members.iter().map(|m| (*m).to_owned()).collect(),
            packages,
            resolve: Resolve { nodes },
        }
    }

    #[test]
    fn rejects_crate_outside_four_layers() {
        let root = Path::new("/ws");
        assert!(classify_member(root, Path::new("/ws/crates/misc/foo/Cargo.toml"), "foo").is_err());
        assert!(classify_member(root, Path::new("/ws/other/foo/Cargo.toml"), "foo").is_err());
        assert!(
            classify_member(root, Path::new("/ws/crates/services/bad/Cargo.toml"), "bad").is_err()
        );
        assert!(
            classify_member(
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
}
