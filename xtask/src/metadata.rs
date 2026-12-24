//! Shared `cargo metadata` loading and workspace layer classification.

use std::{
    collections::HashMap,
    path::{Component, Path, PathBuf},
    process::Command,
};

use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub(crate) struct Metadata {
    pub(crate) workspace_root: String,
    pub(crate) workspace_members: Vec<String>,
    pub(crate) packages: Vec<Package>,
    pub(crate) resolve: Resolve,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Package {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) manifest_path: String,
    pub(crate) dependencies: Vec<Dependency>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Dependency {
    pub(crate) name: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Resolve {
    pub(crate) nodes: Vec<ResolveNode>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ResolveNode {
    pub(crate) id: String,
    pub(crate) deps: Vec<NodeDep>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct NodeDep {
    pub(crate) pkg: String,
    #[serde(default)]
    pub(crate) dep_kinds: Vec<DepKindInfo>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct DepKindInfo {
    pub(crate) kind: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Layer {
    Core,
    Service(String),
    Ui,
    App,
    DevTool,
    Tooling,
}

impl Layer {
    pub(crate) const fn is_product(&self) -> bool {
        !matches!(self, Self::DevTool | Self::Tooling)
    }
}

#[derive(Debug)]
pub(crate) struct ClassifiedMembers<'a> {
    pub(crate) packages_by_id: HashMap<&'a str, &'a Package>,
    pub(crate) members: Vec<(&'a Package, Layer)>,
    pub(crate) violations: Vec<String>,
}

pub(crate) fn workspace_root() -> Result<PathBuf, String> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "failed to resolve workspace root from CARGO_MANIFEST_DIR".to_owned())
}

pub(crate) fn load_workspace_metadata() -> Result<Metadata, String> {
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

pub(crate) fn classify_layer(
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
        ["tools", dir, "Cargo.toml"] if !dir.is_empty() => Ok(Layer::DevTool),
        ["xtask", "Cargo.toml"] if crate_name == "xtask" => Ok(Layer::Tooling),
        _ => Err(format!(
            "crate `{crate_name}` at `{}` must live under `crates/{{core,services,ui,apps}}/*`, `tools/*`, or `xtask/`",
            rel.display()
        )),
    }
}

pub(crate) fn classify_workspace_members(metadata: &Metadata) -> ClassifiedMembers<'_> {
    let packages_by_id: HashMap<&str, &Package> = metadata
        .packages
        .iter()
        .map(|pkg| (pkg.id.as_str(), pkg))
        .collect();

    let ws_root = Path::new(&metadata.workspace_root);
    let mut members = Vec::new();
    let mut violations = Vec::new();

    for member_id in &metadata.workspace_members {
        let Some(pkg) = packages_by_id.get(member_id.as_str()).copied() else {
            violations.push(format!(
                "workspace member `{member_id}` missing from packages"
            ));
            continue;
        };
        match classify_layer(ws_root, Path::new(&pkg.manifest_path), &pkg.name) {
            Ok(layer) => members.push((pkg, layer)),
            Err(err) => violations.push(err),
        }
    }

    ClassifiedMembers {
        packages_by_id,
        members,
        violations,
    }
}
