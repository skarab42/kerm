//! Mechanical enforcement of the four-layer workspace architecture and `xtask` isolation.

use std::collections::{BTreeSet, HashMap};

use crate::metadata::{
    ClassifiedMembers, Layer, Metadata, NodeDep, Package, ResolveNode, classify_workspace_members,
    load_workspace_metadata,
};

#[cfg(test)]
mod tests;

const CORE_AND_SERVICE_BANNED: &[&str] = &[
    "clap",
    "crossterm",
    "keybinds",
    "ratatui",
    "ratatui-textarea",
    "rust-i18n",
    "termina",
    "tui-markdown",
];

const UI_BANNED: &[&str] = &["rust-i18n"];

const KERM_CORE_EXTRA_BANNED: &[&str] =
    &["arboard", "emojis", "jiff", "notify-rust", "nucleo-matcher"];

pub(crate) fn check_boundaries() -> Result<(), String> {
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

pub(crate) fn is_internal_dep_allowed(
    from_name: &str,
    from_layer: &Layer,
    to_layer: &Layer,
) -> bool {
    if from_name == "kerm-core" {
        return false;
    }
    match (from_layer, to_layer) {
        (Layer::Core | Layer::Service(_) | Layer::Ui, Layer::Core)
        | (Layer::Ui, Layer::Ui)
        | (Layer::App | Layer::DevTool, Layer::Core | Layer::Service(_) | Layer::Ui) => true,
        (Layer::Service(from_domain), Layer::Service(to_domain)) => from_domain == to_domain,
        _ => false,
    }
}

fn banned_external_crates(crate_name: &str, layer: &Layer) -> Vec<&'static str> {
    let mut banned = match layer {
        Layer::Core | Layer::Service(_) => CORE_AND_SERVICE_BANNED.to_vec(),
        Layer::Ui => UI_BANNED.to_vec(),
        Layer::App | Layer::DevTool | Layer::Tooling => Vec::new(),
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
    member_layers: &HashMap<&str, &Layer>,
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

pub(crate) fn validate_workspace(metadata: &Metadata) -> Vec<String> {
    let nodes_by_id: HashMap<&str, &ResolveNode> = metadata
        .resolve
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect();

    let ClassifiedMembers {
        packages_by_id,
        members,
        mut violations,
    } = classify_workspace_members(metadata);

    let member_layers: HashMap<&str, &Layer> = members
        .iter()
        .map(|(pkg, layer)| (pkg.name.as_str(), layer))
        .collect();

    for &(pkg, ref layer) in &members {
        check_internal_deps(pkg, layer, &member_layers, &mut violations);
        check_banned_external_deps(pkg, layer, &packages_by_id, &nodes_by_id, &mut violations);
    }

    violations
}
