use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use futures::StreamExt;
use semver::Version;
use serde::Deserialize;

use crate::git::Git;
use crate::internet::{Internet, Most};

const CRATES: &str = "registry+https://github.com/rust-lang/crates.io-index";
const NPM: &str = "https://registry.npmjs.org/";
const LOCKFILES: usize = 6;
const PACKAGES: usize = 200;
const AT_ONCE: usize = 8;
const INDEX: Most = Most::Whole(2 * 1024 * 1024);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Registry {
    Crates,
    Npm,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Package {
    pub registry: Registry,
    pub name: String,
    pub version: Version,
}

impl Package {
    pub(super) fn key(&self) -> String {
        let registry = match self.registry {
            Registry::Crates => "crates",
            Registry::Npm => "npm",
        };
        format!("{registry}:{}@{}", self.name, self.version)
    }

    pub(super) fn page(&self) -> String {
        match self.registry {
            Registry::Crates => format!("https://crates.io/crates/{}", self.name),
            Registry::Npm => format!("https://www.npmjs.com/package/{}", self.name),
        }
    }

    fn index(&self) -> String {
        let name = &self.name;
        match self.registry {
            Registry::Npm => format!("{NPM}-/package/{name}/dist-tags"),
            Registry::Crates => {
                let name = name.to_ascii_lowercase();
                let part = |from, to| name.get(from..to).unwrap_or_default().to_owned();
                let folder = match name.len() {
                    0..=2 => name.len().to_string(),
                    3 => format!("3/{}", part(0, 1)),
                    _ => format!("{}/{}", part(0, 2), part(2, 4)),
                };
                format!("https://index.crates.io/{folder}/{name}")
            }
        }
    }
}

#[derive(Deserialize)]
struct CargoLock {
    #[serde(default)]
    package: Vec<Locked>,
}

#[derive(Deserialize)]
struct Locked {
    name: String,
    version: String,
    source: Option<String>,
    #[serde(default)]
    dependencies: Vec<String>,
}

fn crates(text: &str) -> Vec<Package> {
    let Ok(lock) = toml::from_str::<CargoLock>(text) else {
        return Vec::new();
    };
    let wanted: BTreeSet<&str> = lock
        .package
        .iter()
        .filter(|package| package.source.is_none())
        .flat_map(|package| &package.dependencies)
        .map(String::as_str)
        .collect();
    lock.package
        .iter()
        .filter(|package| package.source.as_deref() == Some(CRATES))
        .filter(|package| {
            wanted.contains(package.name.as_str())
                || wanted.contains(format!("{} {}", package.name, package.version).as_str())
        })
        .filter_map(|package| {
            Some(Package {
                registry: Registry::Crates,
                name: package.name.clone(),
                version: package.version.parse().ok()?,
            })
        })
        .collect()
}

#[derive(Deserialize)]
struct PackageLock {
    #[serde(default)]
    packages: BTreeMap<String, Installed>,
}

#[derive(Deserialize)]
struct Installed {
    version: Option<String>,
    resolved: Option<String>,
    #[serde(default)]
    dependencies: BTreeMap<String, String>,
    #[serde(default, rename = "devDependencies")]
    dev_dependencies: BTreeMap<String, String>,
}

fn npm(text: &str) -> Vec<Package> {
    let Ok(lock) = serde_json::from_str::<PackageLock>(text) else {
        return Vec::new();
    };
    let Some(own) = lock.packages.get("") else {
        return Vec::new();
    };
    own.dependencies
        .keys()
        .chain(own.dev_dependencies.keys())
        .filter_map(|name| {
            let installed = lock.packages.get(&format!("node_modules/{name}"))?;
            let public = installed
                .resolved
                .as_ref()
                .is_some_and(|from| from.starts_with(NPM));
            Some(Package {
                registry: Registry::Npm,
                name: name.clone(),
                version: installed.version.as_ref()?.parse().ok()?,
            })
            .filter(|_| public)
        })
        .collect()
}

pub(super) async fn used(git: &Git, root: &Path) -> Vec<Package> {
    let mut locks: Vec<String> = git
        .listed_files()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|path| {
            ["Cargo.lock", "package-lock.json"].contains(&path.rsplit('/').next().unwrap_or(path))
                && !path.contains("node_modules/")
                && !path.contains("vendor/")
                && !path.contains("fixtures/")
        })
        .collect();
    locks.sort_by_key(|path| (path.matches('/').count(), path.clone()));
    locks.truncate(LOCKFILES);
    let mut found: BTreeMap<(Registry, String), Package> = BTreeMap::new();
    for path in locks {
        let text = std::fs::read_to_string(root.join(&path)).unwrap_or_default();
        let packages = if path.ends_with(".json") {
            npm(&text)
        } else {
            crates(&text)
        };
        for package in packages {
            let newest = found
                .entry((package.registry, package.name.clone()))
                .or_insert_with(|| package.clone());
            if package.version > newest.version {
                *newest = package;
            }
        }
    }
    found.into_values().take(PACKAGES).collect()
}

fn breaks(from: &Version, to: &Version) -> bool {
    to > from
        && (to.major, to.minor) != (from.major, from.minor)
        && (to.major != from.major || to.major == 0)
}

#[derive(Deserialize)]
struct Published {
    vers: String,
    #[serde(default)]
    yanked: bool,
}

#[derive(Deserialize)]
struct Tags {
    latest: String,
}

fn latest(registry: Registry, body: &[u8]) -> Option<Version> {
    match registry {
        Registry::Npm => serde_json::from_slice::<Tags>(body)
            .ok()?
            .latest
            .parse()
            .ok(),
        Registry::Crates => body
            .split(|byte| *byte == b'\n')
            .filter_map(|line| serde_json::from_slice::<Published>(line).ok())
            .filter(|published| !published.yanked)
            .filter_map(|published| published.vers.parse::<Version>().ok())
            .filter(|version| version.pre.is_empty())
            .max(),
    }
}

pub(super) async fn outdated(web: &Internet, used: Vec<Package>) -> Vec<Package> {
    let asked = used.into_iter().map(async |package| {
        let page = web.read(&package.index(), INDEX).await.ok()?;
        let version = latest(package.registry, &page.body)?;
        breaks(&package.version, &version).then_some(Package { version, ..package })
    });
    let found: Vec<Option<Package>> = futures::stream::iter(asked)
        .buffered(AT_ONCE)
        .collect()
        .await;
    found.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(packages: &[Package]) -> Vec<String> {
        packages.iter().map(Package::key).collect()
    }

    #[test]
    fn only_direct_dependencies_from_a_public_registry_are_looked_up() {
        let lock = format!(
            r#"
            [[package]]
            name = "ours"
            version = "0.1.0"
            dependencies = ["serde", "rand 0.9.0", "secret", "forked"]
            [[package]]
            name = "serde"
            version = "1.0.0"
            source = "{CRATES}"
            dependencies = ["serde_core"]
            [[package]]
            name = "serde_core"
            version = "1.0.0"
            source = "{CRATES}"
            [[package]]
            name = "rand"
            version = "0.9.0"
            source = "{CRATES}"
            [[package]]
            name = "rand"
            version = "0.8.0"
            source = "{CRATES}"
            [[package]]
            name = "secret"
            version = "1.0.0"
            source = "registry+https://crates.example.com/index"
            [[package]]
            name = "forked"
            version = "1.0.0"
            source = "git+https://github.com/a/forked"
            "#
        );
        assert_eq!(
            named(&crates(&lock)),
            ["crates:serde@1.0.0", "crates:rand@0.9.0"]
        );
        let lock = serde_json::json!({ "packages": {
            "": { "dependencies": { "react": "^19", "@corp/inside": "^1" }, "devDependencies": { "vite": "^7" } },
            "node_modules/react": { "version": "19.0.0", "resolved": "https://registry.npmjs.org/react/-/react-19.0.0.tgz" },
            "node_modules/vite": { "version": "7.0.0", "resolved": "https://registry.npmjs.org/vite/-/vite-7.0.0.tgz" },
            "node_modules/@corp/inside": { "version": "1.0.0", "resolved": "https://npm.corp.example/inside.tgz" }
        } });
        assert_eq!(
            named(&npm(&lock.to_string())),
            ["npm:react@19.0.0", "npm:vite@7.0.0"]
        );
    }

    #[test]
    fn only_a_version_that_an_update_would_not_bring_is_news() {
        for (from, to, news) in [
            ("1.2.0", "1.9.0", false),
            ("1.2.0", "2.0.0", true),
            ("0.10.1", "0.11.0", true),
            ("0.10.1", "0.10.2", false),
            ("2.0.0", "1.9.0", false),
        ] {
            assert_eq!(
                breaks(&from.parse().unwrap(), &to.parse().unwrap()),
                news,
                "{from} {to}"
            );
        }
    }

    #[tokio::test]
    async fn the_index_names_the_newest_final_version() {
        let index = br#"{"name":"nsh","vers":"0.10.1","yanked":false}
{"name":"nsh","vers":"0.11.0","yanked":false}
{"name":"nsh","vers":"0.12.0","yanked":true}
{"name":"nsh","vers":"0.13.0-rc.1","yanked":false}"#;
        let web = Internet::shelf(&[
            ("https://index.crates.io/3/n/nsh", index),
            (
                "https://registry.npmjs.org/-/package/vite/dist-tags",
                br#"{"latest":"7.1.0"}"#,
            ),
        ]);
        let package = |registry, name: &str, version: &str| Package {
            registry,
            name: name.into(),
            version: version.parse().unwrap(),
        };
        let used = vec![
            package(Registry::Crates, "nsh", "0.10.1"),
            package(Registry::Npm, "vite", "7.0.0"),
            package(Registry::Npm, "gone", "1.0.0"),
        ];
        assert_eq!(named(&outdated(&web, used).await), ["crates:nsh@0.11.0"]);
    }
}
