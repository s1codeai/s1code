use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::{check_app::NSH_VERSION, source::relative};

const MANIFESTS: [&str; 2] = ["Cargo.toml", "app/ext/s1-native/Cargo.toml"];
const APP_MANIFEST: &str = "app/nsh.json";
const APP_LOCK: &str = "app/nsh.lock";

use Kind::Normal;

const ALLOWED: &[(&str, &[(&str, Kind)])] = &[
    ("s1-wire", &[]),
    ("s1-protocol", &[]),
    ("s1-transport", &[("s1-wire", Normal)]),
    ("s1-provider", &[("s1-protocol", Normal)]),
    (
        "s1-acp",
        &[
            ("s1-protocol", Normal),
            ("s1-provider", Normal),
            ("s1-provider", Kind::Dev),
        ],
    ),
    (
        "s1-claude",
        &[
            ("s1-protocol", Normal),
            ("s1-provider", Normal),
            ("s1-provider", Kind::Dev),
        ],
    ),
    (
        "s1-codex",
        &[
            ("s1-protocol", Normal),
            ("s1-provider", Normal),
            ("s1-provider", Kind::Dev),
        ],
    ),
    (
        "s1-pi",
        &[
            ("s1-protocol", Normal),
            ("s1-provider", Normal),
            ("s1-provider", Kind::Dev),
        ],
    ),
    (
        "s1-opencode",
        &[
            ("s1-protocol", Normal),
            ("s1-provider", Normal),
            ("s1-provider", Kind::Dev),
        ],
    ),
    (
        "s1-client-core",
        &[
            ("s1-protocol", Normal),
            ("s1-provider", Kind::Dev),
            ("s1-transport", Normal),
            ("s1-transport", Kind::Dev),
        ],
    ),
    (
        "s1-daemon",
        &[
            ("s1-acp", Normal),
            ("s1-claude", Normal),
            ("s1-client-core", Normal),
            ("s1-codex", Normal),
            ("s1-opencode", Normal),
            ("s1-pi", Normal),
            ("s1-protocol", Normal),
            ("s1-provider", Normal),
            ("s1-provider", Kind::Dev),
            ("s1-transport", Normal),
            ("s1-transport", Kind::Dev),
        ],
    ),
    (
        "s1-native",
        &[("s1-client-core", Normal), ("s1-protocol", Normal)],
    ),
    (
        "xtask",
        &[
            ("s1-daemon", Normal),
            ("s1-protocol", Normal),
            ("s1-provider", Normal),
        ],
    ),
];

const RULES: &str = "docs/ARCHITECTURE.md#dependencies";
const TABLE: &str = "ALLOWED in xtask/src/check_deps.rs";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Normal,
    Dev,
    Build,
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Kind::Normal => "dependencies",
            Kind::Dev => "dev-dependencies",
            Kind::Build => "build-dependencies",
        })
    }
}

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    manifest_path: PathBuf,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    name: String,
    path: Option<PathBuf>,
    kind: Option<Kind>,
    target: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub kind: Kind,
    pub manifest: String,
    pub target: Option<String>,
}

impl Edge {
    fn section(&self) -> String {
        match &self.target {
            Some(target) => format!("[target.'{target}'.{}]", self.kind),
            None => format!("[{}]", self.kind),
        }
    }
}

#[derive(Debug, Default)]
pub struct Graph {
    pub crates: BTreeSet<String>,
    pub edges: Vec<Edge>,
}

impl Graph {
    fn add(&mut self, root: &Path, metadata: Metadata) {
        for package in metadata.packages {
            let manifest = relative(root, &package.manifest_path);
            for dependency in package.dependencies {
                if dependency.path.is_none() {
                    continue;
                }
                self.edges.push(Edge {
                    from: package.name.clone(),
                    to: dependency.name,
                    kind: dependency.kind.unwrap_or(Kind::Normal),
                    manifest: manifest.clone(),
                    target: dependency.target,
                });
            }
            self.crates.insert(package.name);
        }
        self.edges.sort();
        self.edges.dedup();
    }
}

pub fn problems(graph: &Graph, allowed: &[(&str, &[(&str, Kind)])]) -> Vec<String> {
    let table: BTreeMap<&str, BTreeSet<(&str, Kind)>> = allowed
        .iter()
        .map(|(from, to)| (*from, to.iter().copied().collect()))
        .collect();
    let mut found: BTreeSet<(&str, &str, Kind)> = BTreeSet::new();
    let mut problems = Vec::new();
    for edge in &graph.edges {
        found.insert((&edge.from, &edge.to, edge.kind));
        let Some(targets) = table.get(edge.from.as_str()) else {
            continue;
        };
        if !targets.contains(&(edge.to.as_str(), edge.kind)) {
            problems.push(format!(
                "{} {}: {} may not depend on {} as {}. Allowed: {}. Keep the layering in {RULES}; if this edge is intended, add it to {TABLE} and explain why in {RULES}.",
                edge.manifest,
                edge.section(),
                edge.from,
                edge.to,
                edge.kind,
                permitted(targets)
            ));
        }
    }
    for name in &graph.crates {
        if !table.contains_key(name.as_str()) {
            problems.push(format!(
                "{name}: internal crate is not listed in {TABLE}. Add it with the crates it may depend on and describe its layer in {RULES}."
            ));
        }
    }
    for (from, targets) in &table {
        if !graph.crates.contains(*from) {
            problems.push(format!(
                "{from}: listed in {TABLE} but no such crate exists. Remove the entry and update {RULES}."
            ));
            continue;
        }
        for (to, kind) in targets {
            if !found.contains(&(*from, *to, *kind)) {
                problems.push(format!(
                    "{from} -> {to} ({kind}): listed in {TABLE} but the dependency no longer exists. Remove it from the table and update {RULES}."
                ));
            }
        }
    }
    problems
}

fn permitted(targets: &BTreeSet<(&str, Kind)>) -> String {
    if targets.is_empty() {
        return "no internal crates".to_owned();
    }
    targets
        .iter()
        .map(|(to, kind)| format!("{to} ({kind})"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn metadata(root: &Path, manifest: &str) -> Result<Metadata> {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--manifest-path",
        ])
        .arg(root.join(manifest))
        .current_dir(root)
        .output()
        .with_context(|| format!("starting `cargo metadata` for {manifest}"))?;
    if !output.status.success() {
        bail!(
            "`cargo metadata` failed for {manifest}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    serde_json::from_slice(&output.stdout)
        .with_context(|| format!("parsing `cargo metadata` output for {manifest}"))
}

fn manifest_value(root: &Path, manifest: &str, path: &[&str]) -> Result<toml::Value> {
    let text =
        fs::read_to_string(root.join(manifest)).with_context(|| format!("reading {manifest}"))?;
    let mut value: toml::Value =
        toml::from_str(&text).with_context(|| format!("parsing {manifest}"))?;
    for key in path {
        value = value
            .get(*key)
            .cloned()
            .with_context(|| format!("{manifest} has no [{}] table", path.join(".")))?;
    }
    Ok(value)
}

fn lint_tables(root: &Path) -> Result<Vec<String>> {
    let [workspace, native] = MANIFESTS;
    let shared = manifest_value(root, workspace, &["workspace", "lints"])?;
    let copied = manifest_value(root, native, &["lints"])?;
    if shared == copied {
        return Ok(Vec::new());
    }
    Ok(vec![format!(
        "{native}: [lints] differs from [workspace.lints] in {workspace}. The native crate builds outside the workspace, so copy the table verbatim."
    )])
}

fn text(value: &toml::Value, manifest: &str, path: &str) -> Result<String> {
    value
        .as_str()
        .map(str::to_owned)
        .with_context(|| format!("{manifest} {path} is not a string"))
}

fn app_versions(root: &Path) -> Result<[(&'static str, String); 2]> {
    let read = |file: &str| -> Result<serde_json::Value> {
        let text =
            fs::read_to_string(root.join(file)).with_context(|| format!("reading {file}"))?;
        serde_json::from_str(&text).with_context(|| format!("parsing {file}"))
    };
    let manifest = read(APP_MANIFEST)?;
    let app = manifest["version"]
        .as_str()
        .with_context(|| format!("{APP_MANIFEST} has no version"))?;
    let lock = read(APP_LOCK)?;
    let native = lock["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|package| package["name"] == "s1-native")
        .and_then(|package| package["version"].as_str())
        .with_context(|| format!("{APP_LOCK} has no s1-native package version"))?;
    Ok([
        (APP_MANIFEST, app.to_owned()),
        (APP_LOCK, native.to_owned()),
    ])
}

pub fn version_problems(release: &str, found: &[(&str, String)]) -> Vec<String> {
    found
        .iter()
        .filter(|(_, version)| version != release)
        .map(|(file, version)| {
            format!(
                "{file}: version {version} differs from {release} in Cargo.toml [workspace.package]. Bump every release version together: tags must match it and nightlies are named after it (docs/RELEASE.md)."
            )
        })
        .collect()
}

fn versions(root: &Path) -> Result<(String, Vec<String>)> {
    let [workspace, native] = MANIFESTS;
    let release = text(
        &manifest_value(root, workspace, &["workspace", "package", "version"])?,
        workspace,
        "[workspace.package] version",
    )?;
    let native_version = text(
        &manifest_value(root, native, &["package", "version"])?,
        native,
        "[package] version",
    )?;
    let mut found = vec![(native, native_version)];
    found.extend(app_versions(root)?);
    let mut problems = version_problems(&release, &found);
    problems.extend(nsh_pins(root, native)?);
    Ok((release, problems))
}

fn nsh_pins(root: &Path, native: &str) -> Result<Vec<String>> {
    let common = manifest_value(root, native, &["dependencies"])?;
    let web = manifest_value(
        root,
        native,
        &["target", r#"cfg(target_arch = "wasm32")"#, "dependencies"],
    )?;
    let mac = manifest_value(
        root,
        native,
        &["target", r#"cfg(target_os = "macos")"#, "dependencies"],
    )?;
    let pin = format!("={NSH_VERSION}");
    let mut problems = Vec::new();
    for (name, deps) in [
        ("nsh-core", common),
        ("nsh-dev", web),
        ("nsh-platform-macos", mac),
    ] {
        let version = deps
            .get(name)
            .filter(|dep| dep.get("optional").and_then(toml::Value::as_bool) != Some(true))
            .and_then(|dep| dep.get("version").unwrap_or(dep).as_str());
        if version != Some(&pin) {
            problems.push(format!(
                "{native}: pin {name} to {pin} as a required dependency to match xtask/src/check_app.rs"
            ));
        }
    }
    Ok(problems)
}

pub fn run(root: &Path) -> Result<bool> {
    let mut graph = Graph::default();
    for manifest in MANIFESTS {
        graph.add(root, metadata(root, manifest)?);
    }
    let mut problems = problems(&graph, ALLOWED);
    problems.extend(lint_tables(root)?);
    let (release, version_problems) = versions(root)?;
    problems.extend(version_problems);
    for problem in &problems {
        eprintln!("{problem}");
    }
    if problems.is_empty() {
        println!(
            "check-deps: {} crate(s) and {} internal edge(s) match {TABLE}; both manifests share one lint table and release version {release}",
            graph.crates.len(),
            graph.edges.len()
        );
        Ok(true)
    } else {
        eprintln!("check-deps: {} problem(s)", problems.len());
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use serde_json::json;

    use super::{ALLOWED, Edge, Graph, Kind, Metadata, problems, version_problems};

    fn edge(from: &str, to: &str, kind: Kind) -> Edge {
        Edge {
            from: from.to_owned(),
            to: to.to_owned(),
            kind,
            manifest: format!("crates/{from}/Cargo.toml"),
            target: None,
        }
    }

    fn graph(edges: &[Edge], extra: &[&str]) -> Graph {
        let mut crates: BTreeSet<String> = edges
            .iter()
            .flat_map(|edge| [edge.from.clone(), edge.to.clone()])
            .collect();
        crates.extend(extra.iter().map(|name| (*name).to_owned()));
        Graph {
            crates,
            edges: edges.to_vec(),
        }
    }

    const SMALL: &[(&str, &[(&str, Kind)])] = &[
        ("s1-protocol", &[]),
        ("s1-provider", &[("s1-protocol", Kind::Normal)]),
        (
            "s1-claude",
            &[("s1-protocol", Kind::Normal), ("s1-provider", Kind::Dev)],
        ),
    ];

    fn matching() -> Vec<Edge> {
        vec![
            edge("s1-provider", "s1-protocol", Kind::Normal),
            edge("s1-claude", "s1-protocol", Kind::Normal),
            edge("s1-claude", "s1-provider", Kind::Dev),
        ]
    }

    #[test]
    fn matching_graph_has_no_problems() {
        assert!(problems(&graph(&matching(), &[]), SMALL).is_empty());
    }

    #[test]
    fn reversed_layer_is_reported_with_a_fix() {
        let mut edges = matching();
        edges.push(edge("s1-provider", "s1-claude", Kind::Normal));
        let found = problems(&graph(&edges, &[]), SMALL);
        assert_eq!(found.len(), 1);
        assert!(found[0].starts_with(
            "crates/s1-provider/Cargo.toml [dependencies]: s1-provider may not depend on s1-claude as dependencies."
        ));
        assert!(found[0].contains("Allowed: s1-protocol (dependencies)."));
    }

    #[test]
    fn moving_a_dev_dependency_into_dependencies_is_reported() {
        let edges = [
            edge("s1-provider", "s1-protocol", Kind::Normal),
            edge("s1-claude", "s1-protocol", Kind::Normal),
            edge("s1-claude", "s1-provider", Kind::Normal),
        ];
        let found = problems(&graph(&edges, &[]), SMALL);
        assert!(found.iter().any(|problem| {
            problem.contains("s1-claude may not depend on s1-provider as dependencies")
        }));
        assert!(found.iter().any(|problem| {
            problem.starts_with("s1-claude -> s1-provider (dev-dependencies): listed")
        }));
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn unlisted_crate_and_stale_entries_are_reported() {
        let edges = [
            edge("s1-provider", "s1-protocol", Kind::Normal),
            edge("s1-claude", "s1-protocol", Kind::Normal),
            edge("s1-gemini", "s1-provider", Kind::Normal),
        ];
        let found = problems(&graph(&edges, &[]), SMALL);
        assert!(
            found
                .iter()
                .any(|problem| problem.starts_with("s1-gemini: internal crate is not listed"))
        );
        assert!(found.iter().any(|problem| {
            problem.starts_with("s1-claude -> s1-provider (dev-dependencies): listed")
        }));
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn crate_without_internal_dependencies_still_counts() {
        let allowed: &[(&str, &[(&str, Kind)])] = &[
            ("s1-protocol", &[]),
            ("s1-provider", &[("s1-protocol", Kind::Normal)]),
            (
                "s1-claude",
                &[("s1-protocol", Kind::Normal), ("s1-provider", Kind::Dev)],
            ),
            ("xtask", &[]),
        ];
        assert!(problems(&graph(&matching(), &["xtask"]), allowed).is_empty());
        assert_eq!(
            problems(&graph(&matching(), &["s1-gemini"]), allowed).len(),
            2
        );
    }

    #[test]
    fn metadata_keeps_only_path_dependencies_with_kind_and_target() {
        let metadata: Metadata = serde_json::from_value(json!({
            "packages": [{
                "name": "s1-native",
                "manifest_path": "/repo/app/ext/s1-native/Cargo.toml",
                "dependencies": [
                    { "name": "serde", "path": null, "kind": null, "target": null },
                    { "name": "s1-protocol", "path": "/repo/crates/s1-protocol", "kind": null, "target": null },
                    { "name": "s1-client-core", "path": "/repo/crates/s1-client-core", "kind": null, "target": "cfg(not(target_arch = \"wasm32\"))" },
                    { "name": "s1-wire", "path": "/repo/crates/s1-wire", "kind": "dev", "target": null }
                ]
            }]
        }))
        .unwrap();
        let mut graph = Graph::default();
        graph.add(Path::new("/repo"), metadata);
        assert!(graph.crates.contains("s1-native"));
        let shown: Vec<(&str, Kind, String)> = graph
            .edges
            .iter()
            .map(|edge| (edge.to.as_str(), edge.kind, edge.section()))
            .collect();
        assert_eq!(
            shown,
            [
                (
                    "s1-client-core",
                    Kind::Normal,
                    "[target.'cfg(not(target_arch = \"wasm32\"))'.dependencies]".to_owned()
                ),
                ("s1-protocol", Kind::Normal, "[dependencies]".to_owned()),
                ("s1-wire", Kind::Dev, "[dev-dependencies]".to_owned()),
            ]
        );
        assert!(
            graph
                .edges
                .iter()
                .all(|edge| edge.manifest == "app/ext/s1-native/Cargo.toml")
        );
    }

    #[test]
    fn nsh_dependencies_need_exact_pins_in_their_target_sections() {
        let dir = tempfile::tempdir().unwrap();
        let version = super::NSH_VERSION;
        let exact = format!("={version}");
        let web_pin = format!("nsh-dev = \"{exact}\"");
        let optional = format!(r#"nsh-dev = {{ version = "{exact}", optional = true }}"#);
        for (web, mac, valid) in [
            ("", exact.as_str(), false),
            (&format!("nsh-dev = \"{version}\""), &exact, false),
            (&optional, &exact, false),
            (&web_pin, version, false),
            (&web_pin, &exact, true),
        ] {
            let manifest = format!(
                r#"[dependencies]
nsh-core = "={version}"
[dev-dependencies]
nsh-dev = "={version}"
[target.'cfg(target_arch = "wasm32")'.dependencies]
{web}
[target.'cfg(target_os = "macos")'.dependencies]
nsh-platform-macos = {{ version = "{mac}", default-features = false }}
"#
            );
            std::fs::write(dir.path().join("Cargo.toml"), manifest).unwrap();
            let problems = super::nsh_pins(dir.path(), "Cargo.toml").unwrap();
            assert_eq!(problems.is_empty(), valid, "{web}, {mac}: {problems:?}");
        }
    }

    #[test]
    fn release_versions_must_all_match_the_workspace() {
        let same = [("app/nsh.json", "0.1.2".to_owned())];
        assert!(version_problems("0.1.2", &same).is_empty());
        let stale = [
            ("app/ext/s1-native/Cargo.toml", "0.1.2".to_owned()),
            ("app/nsh.json", "0.1.1".to_owned()),
        ];
        let found = version_problems("0.1.2", &stale);
        assert_eq!(found.len(), 1);
        assert!(found[0].starts_with(
            "app/nsh.json: version 0.1.1 differs from 0.1.2 in Cargo.toml [workspace.package]."
        ));
    }

    #[test]
    fn allowed_table_has_unique_sorted_entries() {
        for (from, targets) in ALLOWED {
            let mut sorted = targets.to_vec();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(&sorted, targets, "{from} targets must be sorted and unique");
        }
    }
}
