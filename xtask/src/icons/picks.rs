use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;

use super::svg::{self, Grid};
use super::{DIR, SetRule, camel, judge, kebab, key, report};

const FOLDER: &str = "picks";
const REGISTRY: &str = "app/assets/icons/picks/picks.toml";
pub const MODULE: &str = "app/src/ui/pickIcons.ts";
const MOTIONS: &str = "app/src/ui/pickMotions.ts";

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Pick {
    pub name: String,
    pub en: String,
    pub zh: String,
    #[serde(default)]
    pub words: String,
    pub icon: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Registry {
    #[serde(default, rename = "pick")]
    picks: Vec<Pick>,
}

#[derive(Default)]
pub struct Picks {
    pub entries: Vec<Pick>,
    pub files: BTreeMap<String, String>,
    motions: String,
}

impl Picks {
    pub fn load(root: &Path) -> Result<Self> {
        let text = fs::read_to_string(root.join(REGISTRY))
            .with_context(|| format!("reading {REGISTRY}"))?;
        let parsed: Registry =
            toml::from_str(&text).with_context(|| format!("parsing {REGISTRY}"))?;
        Ok(Self {
            entries: parsed.picks,
            files: super::read_dir(&root.join(DIR).join(FOLDER))?,
            motions: fs::read_to_string(root.join(MOTIONS))
                .with_context(|| format!("reading {MOTIONS}"))?,
        })
    }

    pub fn stale_motions(&self, icons: &BTreeMap<(Grid, String), String>) -> Vec<String> {
        let mut out = Vec::new();
        for pick in &self.entries {
            let drawing = match &pick.icon {
                Some(icon) => icons.get(&(Grid::Standard, icon.clone())),
                None => self.files.get(&pick.name),
            };
            let start = format!("\n  {}: {{\n", key(&pick.name));
            let parts: String = self
                .motions
                .split_once(&start)
                .and_then(|(_, rest)| rest.split_once("\n  },"))
                .map_or("", |(entry, _)| entry)
                .split_inclusive("/>")
                .filter_map(|mark| mark.rfind('<').map(|from| &mark[from..]))
                .filter(|mark| mark.ends_with("/>"))
                .collect();
            let moving = format!("{}{parts}</svg>", Grid::Standard.header());
            let whole = drawing
                .is_none_or(|still| svg::covers(&moving, still, Grid::Standard).unwrap_or(false));
            let name = &pick.name;
            let detail = if !whole {
                format!("the parts of `{name}` miss ink of its still icon")
            } else if !svg::uncut(&moving, Grid::Standard).unwrap_or(false) {
                format!("a part of `{name}` is drawn past the edge of the grid")
            } else {
                continue;
            };
            let rule = SetRule::Motion;
            out.push(report(MOTIONS, None, rule.id(), &detail, rule.advice()));
        }
        out
    }

    pub fn problems(&self, icons: &BTreeSet<&str>) -> Vec<String> {
        let mut out = Vec::new();
        let mut problem = |path: &str, rule: SetRule, detail: String| {
            out.push(report(path, None, rule.id(), &detail, rule.advice()));
        };
        let mut names = BTreeSet::new();
        for pick in &self.entries {
            let name = pick.name.as_str();
            if !kebab(name) || !names.insert(name) {
                let detail = format!("`{name}` is not kebab-case or is registered twice");
                problem(REGISTRY, SetRule::Name, detail);
            }
            if pick.en.trim().is_empty() || pick.zh.trim().is_empty() {
                let detail = format!("`{name}` needs a label in both languages");
                problem(REGISTRY, SetRule::Meaning, detail);
            }
            let drawn = match &pick.icon {
                Some(icon) => icons.contains(icon.as_str()) && !self.files.contains_key(name),
                None => self.files.contains_key(name),
            };
            if !drawn {
                let detail =
                    format!("`{name}` needs exactly one drawing: its own SVG or a registered icon");
                problem(REGISTRY, SetRule::Missing, detail);
            }
        }
        let mut prints: BTreeMap<u64, &str> = BTreeMap::new();
        for (name, source) in &self.files {
            let path = format!("{DIR}/{FOLDER}/{name}.svg");
            if !names.contains(name.as_str()) {
                let detail = format!("`{name}` is not in {REGISTRY}");
                problem(&path, SetRule::Unregistered, detail);
            }
            if let Ok(print) = svg::fingerprint(source, Grid::Standard)
                && let Some(other) = prints.insert(print, name)
            {
                let detail = format!("`{name}` draws the same picture as `{other}`");
                problem(&path, SetRule::Duplicate, detail);
            }
        }
        for (name, source) in &self.files {
            let path = format!("{DIR}/{FOLDER}/{name}.svg");
            out.extend(judge(&path, name, Grid::Standard, source));
        }
        out
    }

    pub fn module(&self) -> String {
        let mut out = String::from("import { icons } from \"./icons\";\n");
        let mut names: Vec<&String> = self.files.keys().collect();
        names.sort();
        for name in names {
            out.push_str(&format!(
                "import {} from \"../../assets/icons/{FOLDER}/{name}.svg\";\n",
                camel(name)
            ));
        }
        out.push_str("\nexport const pickIcons = {\n");
        for pick in &self.entries {
            let source = match &pick.icon {
                Some(icon) if key(icon) == *icon => format!("icons.{icon}"),
                Some(icon) => format!("icons[\"{icon}\"]"),
                None => camel(&pick.name),
            };
            out.push_str(&format!(
                "  {}: {{ src: {source}, en: {:?}, zh: {:?}, words: {:?} }},\n",
                key(&pick.name),
                pick.en,
                pick.zh,
                pick.words
            ));
        }
        out.push_str("};\n\nexport type PickIconName = keyof typeof pickIcons;\n");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(name: &str, icon: Option<&str>) -> Pick {
        Pick {
            name: name.into(),
            en: "Bolt".into(),
            zh: "闪电".into(),
            words: "快 fast".into(),
            icon: icon.map(str::to_owned),
        }
    }

    fn picks(entries: Vec<Pick>, files: &[(&str, &str)]) -> Picks {
        Picks {
            entries,
            files: files
                .iter()
                .map(|(name, body)| {
                    let source = format!("{}{body}</svg>", Grid::Standard.header());
                    ((*name).to_owned(), source)
                })
                .collect(),
            motions: String::new(),
        }
    }

    #[test]
    fn the_parts_of_a_moving_pick_cover_its_still_icon() {
        let head = "<path d=\"M3 8.125H13V12\"/>";
        let tail = "<circle cx=\"5\" cy=\"11\" r=\"1\"/>";
        let mut set = picks(
            vec![pick("line", None), pick("bolt", Some("zap"))],
            &[("line", &format!("{head}{tail}"))],
        );
        let icons = BTreeMap::from([(
            (Grid::Standard, "zap".to_owned()),
            format!("{}{tail}</svg>", Grid::Standard.header()),
        )]);
        let bolt = format!("\n  bolt: {{\n{tail}\n  }},");
        let cut = "<path d=\"M3 8.125H13\"/><path d=\"M13 8.125V12\"/>";
        set.motions = format!("\n  line: {{\n{cut}{tail}\n  }},{bolt}");
        assert_eq!(set.stale_motions(&icons), Vec::<String>::new());
        for stale in [
            format!("\n  line: {{\n{cut}\n  }},{bolt}"),
            format!("\n  line: {{\n{tail}\n  }},{bolt}{cut}"),
            format!("\n  line: {{\n{cut}{tail}<path d=\"M8 8H20\"/>\n  }},{bolt}"),
            bolt.clone(),
        ] {
            set.motions = stale;
            let found = set.stale_motions(&icons);
            assert_eq!(found.len(), 1);
            assert!(found[0].contains("icon-motion") && found[0].contains("`line`"));
        }
    }

    #[test]
    fn a_pick_draws_its_own_file_or_borrows_an_app_icon() {
        let line = "<path d=\"M3 8.125h10\"/>";
        let icons = BTreeSet::from(["zap"]);
        let good = picks(
            vec![pick("bolt", Some("zap")), pick("line", None)],
            &[("line", line)],
        );
        assert_eq!(good.problems(&icons), Vec::<String>::new());
        let module = good.module();
        assert!(module.contains("bolt: { src: icons.zap, en: \"Bolt\", zh: \"闪电\""));
        assert!(module.contains("import line from \"../../assets/icons/picks/line.svg\";"));

        let bad = picks(
            vec![pick("bolt", Some("gone")), pick("none", None)],
            &[("stray", "<path d=\"M3 8h10\"/>")],
        );
        let found = bad.problems(&icons).join("\n");
        for rule in ["icon-missing", "icon-unregistered", "icon-phase"] {
            assert!(found.contains(rule), "{rule}: {found}");
        }
    }
}
