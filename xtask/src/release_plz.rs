//! Mechanical parity enforcement between workspace product crates and `release-plz.toml`.

use std::{collections::BTreeSet, fs};

use serde::Deserialize;

use crate::metadata::{
    ClassifiedMembers, Metadata, classify_workspace_members, load_workspace_metadata,
    workspace_root,
};

#[cfg(test)]
mod tests;

const EXPECTED_VERSION_GROUP: &str = "kerm";
const EXPECTED_RELEASE_ANCHOR: &str = "kerm-chat";

#[derive(Debug, Deserialize)]
struct ReleasePlzConfig {
    #[serde(default)]
    package: Vec<ReleasePlzPackage>,
}

#[derive(Debug, Deserialize)]
struct ReleasePlzPackage {
    name: String,
    #[serde(default)]
    release: bool,
    version_group: Option<String>,
    #[serde(default)]
    changelog_include: Vec<String>,
}

pub(crate) fn check_release_plz() -> Result<(), String> {
    let root = workspace_root()?;
    let config_path = root.join("release-plz.toml");
    let config_toml = fs::read_to_string(&config_path)
        .map_err(|err| format!("failed to read `{}`: {err}", config_path.display()))?;
    let metadata = load_workspace_metadata()?;

    let violations = validate_release_plz(&metadata, &config_toml);
    if !violations.is_empty() {
        return Err(format!(
            "release-plz.toml parity violations:\n- {}",
            violations.join("\n- ")
        ));
    }
    Ok(())
}

fn check_package_entries(
    product_crates: &BTreeSet<&str>,
    tooling_crates: &BTreeSet<&str>,
    packages: &[ReleasePlzPackage],
    violations: &mut Vec<String>,
) {
    let mut seen = BTreeSet::new();

    for entry in packages {
        let name = entry.name.as_str();
        if !seen.insert(name) {
            violations.push(format!("duplicate `[[package]]` entry for `{name}`"));
        }
        if tooling_crates.contains(name) {
            violations.push(format!(
                "tooling crate `{name}` must not be listed in `release-plz.toml`"
            ));
            continue;
        }
        if !product_crates.contains(name) {
            violations.push(format!(
                "unknown/stale `[[package]]` entry `{name}` in `release-plz.toml`"
            ));
            continue;
        }
        if entry.version_group.as_deref() != Some(EXPECTED_VERSION_GROUP) {
            violations.push(format!(
                "`[[package]]` `{name}` must set `version_group = \"{EXPECTED_VERSION_GROUP}\"`"
            ));
        }
    }

    for &crate_name in product_crates {
        if !seen.contains(crate_name) {
            violations.push(format!(
                "product crate `{crate_name}` is missing a `[[package]]` entry in `release-plz.toml`"
            ));
        }
    }
}

fn check_changelog_include(
    anchor: &ReleasePlzPackage,
    product_crates: &BTreeSet<&str>,
    tooling_crates: &BTreeSet<&str>,
    violations: &mut Vec<String>,
) {
    let mut seen = BTreeSet::new();

    for raw in &anchor.changelog_include {
        let name = raw.as_str();
        if !seen.insert(name) {
            violations.push(format!(
                "duplicate `changelog_include` entry `{name}` on `{}`",
                anchor.name
            ));
        }
        if name == anchor.name {
            violations.push(format!(
                "release anchor `{}` must not list itself in `changelog_include`",
                anchor.name
            ));
        } else if tooling_crates.contains(name) {
            violations.push(format!(
                "tooling crate `{name}` must not appear in `changelog_include`"
            ));
        } else if !product_crates.contains(name) {
            violations.push(format!(
                "unknown/stale `changelog_include` entry `{name}` on `{}`",
                anchor.name
            ));
        }
    }

    for &crate_name in product_crates {
        if crate_name != anchor.name && !seen.contains(crate_name) {
            violations.push(format!(
                "product crate `{crate_name}` is missing from `{}` `changelog_include`",
                anchor.name
            ));
        }
    }
}

fn check_release_anchor(
    product_crates: &BTreeSet<&str>,
    tooling_crates: &BTreeSet<&str>,
    packages: &[ReleasePlzPackage],
    violations: &mut Vec<String>,
) {
    let anchors: Vec<&ReleasePlzPackage> = packages.iter().filter(|pkg| pkg.release).collect();

    if anchors.len() != 1 {
        let names: Vec<&str> = anchors.iter().map(|pkg| pkg.name.as_str()).collect();
        violations.push(format!(
            "expected exactly one `release = true` anchor (`{EXPECTED_RELEASE_ANCHOR}`), found {names:?}"
        ));
        return;
    }

    let anchor = anchors[0];
    if anchor.name != EXPECTED_RELEASE_ANCHOR {
        violations.push(format!(
            "expected release anchor `{EXPECTED_RELEASE_ANCHOR}`, found `{}`",
            anchor.name
        ));
    }

    check_changelog_include(anchor, product_crates, tooling_crates, violations);

    for pkg in packages {
        if !pkg.release && !pkg.changelog_include.is_empty() {
            violations.push(format!(
                "non-anchor package `{}` must not set `changelog_include`",
                pkg.name
            ));
        }
    }
}

pub(crate) fn validate_release_plz(metadata: &Metadata, config_toml: &str) -> Vec<String> {
    let ClassifiedMembers {
        members,
        mut violations,
        ..
    } = classify_workspace_members(metadata);

    let config: ReleasePlzConfig = match toml::from_str(config_toml) {
        Ok(parsed) => parsed,
        Err(err) => {
            violations.push(format!("failed to parse `release-plz.toml`: {err}"));
            return violations;
        }
    };

    let mut product_crates = BTreeSet::new();
    let mut tooling_crates = BTreeSet::new();
    for &(pkg, ref layer) in &members {
        if layer.is_product() {
            product_crates.insert(pkg.name.as_str());
        } else {
            tooling_crates.insert(pkg.name.as_str());
        }
    }

    check_package_entries(
        &product_crates,
        &tooling_crates,
        &config.package,
        &mut violations,
    );
    check_release_anchor(
        &product_crates,
        &tooling_crates,
        &config.package,
        &mut violations,
    );

    violations
}
