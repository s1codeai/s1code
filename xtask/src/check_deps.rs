use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::source::relative;

const MANIFESTS: [&str; 2] = ["Cargo.toml", "app/ext/s1-native/Cargo.toml"];

const ALLOWED: &[(&str, &[&str])] = &[
    ("s1-wire", &[]),
    ("s1-protocol", &[]),
    ("s1-transport", &["s1-wire"]),
    ("s1-provider", &["s1-protocol"]),
    ("s1-claude", &["s1-protocol", "s1-provider"]),
    ("s1-codex", &["s1-protocol", "s1-provider"]),
    ("s1-client-core", &["s1-protocol", "s1-transport"]),
    (
        "s1-daemon",
        &[
            "s1-claude",
            "s1-client-core",
            "s1-codex",
            "s1-protocol",
            "s1-provider",
            "s1-transport",
        ],
    ),
    ("s1-native", &["s1-client-core", "s1-protocol"]),
    ("xtask", &[]),
];

const RULES: &str = "docs/ARCHITECTURE.md §5";
const TABLE: &str = "ALLOWED in xtask/src/check_deps.rs";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub manifest: String,
    pub section: String,
}

#[derive(Debug, Default)]
pub struct Graph {
    pub crates: BTreeSet<String>,
    pub edges: Vec<Edge>,
}

impl Graph {
    pub fn add_metadata(&mut self, root: &Path, metadata: &Value) -> Result<()> {
        let packages = metadata["packages"]
            .as_array()
            .context("cargo metadata has no packages array")?;
        for package in packages {
            let name = package["name"].as_str().context("package without name")?;
            self.crates.insert(name.to_owned());
            self.edges.extend(edges_of(root, package)?);
        }
        self.edges.sort();
        self.edges.dedup();
        Ok(())
    }
}

fn edges_of(root: &Path, package: &Value) -> Result<Vec<Edge>> {
    let from = package["name"].as_str().context("package without name")?;
    let manifest = package["manifest_path"]
        .as_str()
        .context("package without manifest_path")?;
    let manifest = relative(root, Path::new(manifest));
    let mut edges = Vec::new();
    for dependency in package["dependencies"].as_array().into_iter().flatten() {
        if dependency["path"].as_str().is_none() {
            continue;
        }
        let to = dependency["name"]
            .as_str()
            .context("dependency without name")?;
        edges.push(Edge {
            from: from.to_owned(),
            to: to.to_owned(),
            manifest: manifest.clone(),
            section: section(dependency),
        });
    }
    Ok(edges)
}

fn section(dependency: &Value) -> String {
    let table = match dependency["kind"].as_str() {
        Some("dev") => "dev-dependencies",
        Some("build") => "build-dependencies",
        _ => "dependencies",
    };
    match dependency["target"].as_str() {
        Some(target) => format!("[target.'{target}'.{table}]"),
        None => format!("[{table}]"),
    }
}

pub fn problems(graph: &Graph, allowed: &[(&str, &[&str])]) -> Vec<String> {
    let table: BTreeMap<&str, BTreeSet<&str>> = allowed
        .iter()
        .map(|(from, to)| (*from, to.iter().copied().collect()))
        .collect();
    let packages: BTreeSet<&str> = graph.crates.iter().map(String::as_str).collect();
    let mut found: BTreeSet<(&str, &str)> = BTreeSet::new();
    let mut problems = Vec::new();
    for edge in &graph.edges {
        found.insert((edge.from.as_str(), edge.to.as_str()));
        let Some(targets) = table.get(edge.from.as_str()) else {
            continue;
        };
        if !targets.contains(edge.to.as_str()) {
            let permitted = if targets.is_empty() {
                "no internal crates".to_owned()
            } else {
                targets.iter().copied().collect::<Vec<_>>().join(", ")
            };
            problems.push(format!(
                "{} {}: {} may not depend on {}. It may depend on: {permitted}. Keep the layering in {RULES}; if this edge is intended, add it to {TABLE} and explain why in {RULES}.",
                edge.manifest, edge.section, edge.from, edge.to
            ));
        }
    }
    for package in &packages {
        if !table.contains_key(package) {
            problems.push(format!(
                "{package}: internal crate is not listed in {TABLE}. Add it with the crates it may depend on and describe its layer in {RULES}."
            ));
        }
    }
    for (from, targets) in &table {
        if !packages.contains(from) {
            problems.push(format!(
                "{from}: listed in {TABLE} but no such crate exists. Remove the entry and update {RULES}."
            ));
            continue;
        }
        for to in targets {
            if !found.contains(&(*from, *to)) {
                problems.push(format!(
                    "{from} -> {to}: listed in {TABLE} but the dependency no longer exists. Remove it from the table and update {RULES}."
                ));
            }
        }
    }
    problems
}

fn metadata(root: &Path, manifest: &str) -> Result<Value> {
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

pub fn run(root: &Path) -> Result<bool> {
    let mut graph = Graph::default();
    for manifest in MANIFESTS {
        graph.add_metadata(root, &metadata(root, manifest)?)?;
    }
    let problems = problems(&graph, ALLOWED);
    for problem in &problems {
        eprintln!("{problem}");
    }
    if problems.is_empty() {
        println!(
            "check-deps: {} crate(s) and {} internal edge(s) match {TABLE}",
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
    use std::path::Path;

    use serde_json::json;

    use super::{ALLOWED, Edge, Graph, problems};

    fn edge(from: &str, to: &str) -> Edge {
        Edge {
            from: from.to_owned(),
            to: to.to_owned(),
            manifest: format!("crates/{from}/Cargo.toml"),
            section: "[dependencies]".to_owned(),
        }
    }

    fn graph(edges: &[Edge], extra: &[&str]) -> Graph {
        let mut crates: std::collections::BTreeSet<String> = edges
            .iter()
            .flat_map(|edge| [edge.from.clone(), edge.to.clone()])
            .collect();
        crates.extend(extra.iter().map(|name| (*name).to_owned()));
        Graph {
            crates,
            edges: edges.to_vec(),
        }
    }

    const SMALL: &[(&str, &[&str])] = &[
        ("s1-protocol", &[]),
        ("s1-provider", &["s1-protocol"]),
        ("s1-claude", &["s1-protocol", "s1-provider"]),
    ];

    #[test]
    fn matching_graph_has_no_problems() {
        let edges = [
            edge("s1-provider", "s1-protocol"),
            edge("s1-claude", "s1-protocol"),
            edge("s1-claude", "s1-provider"),
        ];
        assert!(problems(&graph(&edges, &[]), SMALL).is_empty());
    }

    #[test]
    fn reversed_layer_is_reported_with_a_fix() {
        let edges = [
            edge("s1-provider", "s1-protocol"),
            edge("s1-provider", "s1-claude"),
            edge("s1-claude", "s1-protocol"),
            edge("s1-claude", "s1-provider"),
        ];
        let found = problems(&graph(&edges, &[]), SMALL);
        assert_eq!(found.len(), 1);
        assert!(found[0].starts_with(
            "crates/s1-provider/Cargo.toml [dependencies]: s1-provider may not depend on s1-claude."
        ));
        assert!(found[0].contains("It may depend on: s1-protocol."));
    }

    #[test]
    fn unlisted_crate_and_stale_entries_are_reported() {
        let edges = [
            edge("s1-provider", "s1-protocol"),
            edge("s1-claude", "s1-protocol"),
            edge("s1-gemini", "s1-provider"),
        ];
        let found = problems(&graph(&edges, &[]), SMALL);
        assert!(
            found
                .iter()
                .any(|problem| problem.starts_with("s1-gemini: internal crate is not listed"))
        );
        assert!(
            found
                .iter()
                .any(|problem| problem.starts_with("s1-claude -> s1-provider: listed"))
        );
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn crate_without_internal_dependencies_still_counts() {
        let edges = [
            edge("s1-provider", "s1-protocol"),
            edge("s1-claude", "s1-protocol"),
            edge("s1-claude", "s1-provider"),
        ];
        let allowed: &[(&str, &[&str])] = &[
            ("s1-protocol", &[]),
            ("s1-provider", &["s1-protocol"]),
            ("s1-claude", &["s1-protocol", "s1-provider"]),
            ("xtask", &[]),
        ];
        assert!(problems(&graph(&edges, &["xtask"]), allowed).is_empty());
        let found = problems(&graph(&edges, &["s1-gemini"]), allowed);
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn metadata_keeps_only_path_dependencies_and_names_their_section() {
        let metadata = json!({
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
        });
        let mut graph = Graph::default();
        graph.add_metadata(Path::new("/repo"), &metadata).unwrap();
        assert!(graph.crates.contains("s1-native"));
        let shown: Vec<(&str, &str, &str)> = graph
            .edges
            .iter()
            .map(|edge| {
                (
                    edge.to.as_str(),
                    edge.manifest.as_str(),
                    edge.section.as_str(),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                (
                    "s1-client-core",
                    "app/ext/s1-native/Cargo.toml",
                    "[target.'cfg(not(target_arch = \"wasm32\"))'.dependencies]"
                ),
                (
                    "s1-protocol",
                    "app/ext/s1-native/Cargo.toml",
                    "[dependencies]"
                ),
                (
                    "s1-wire",
                    "app/ext/s1-native/Cargo.toml",
                    "[dev-dependencies]"
                ),
            ]
        );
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
