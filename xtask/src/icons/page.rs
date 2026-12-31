use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde_json::{Map, Value, json};

use super::svg::{self, Grid};
use super::{Family, Set};

const TEMPLATE: &str = include_str!("page.html");
const DATA_SLOT: &str = "__ICONS_DATA__";
const THEME: &str = "app/theme.json";
pub const TOKENS: [&str; 9] = [
    "background",
    "sidebar",
    "raised",
    "fg-1",
    "fg-2",
    "fg-3",
    "fg-4",
    "surface-2",
    "line-1",
];

pub fn theme(root: &Path) -> Result<[Map<String, Value>; 2]> {
    let source =
        fs::read_to_string(root.join(THEME)).with_context(|| format!("reading {THEME}"))?;
    let parsed: Value =
        serde_json::from_str(&source).with_context(|| format!("parsing {THEME}"))?;
    let pick = |mode: &str| -> Map<String, Value> {
        TOKENS
            .iter()
            .filter_map(|token| {
                parsed["cssVars"][mode][*token]
                    .as_str()
                    .map(|value| ((*token).to_owned(), Value::String(value.to_owned())))
            })
            .collect()
    };
    Ok([pick("light"), pick("dark")])
}

fn inline(source: &str) -> String {
    svg::inner(source).replace("\"black\"", "\"currentColor\"")
}

pub fn render(root: &Path, set: &Set) -> Result<String> {
    let [light, dark] = theme(root)?;
    let icons: Vec<Value> = set
        .entries
        .iter()
        .map(|entry| {
            json!({
                "name": entry.name,
                "meaning": entry.meaning,
                "family": entry.family.id(),
                "body": set.source(Grid::Standard, &entry.name).map(inline),
                "micro": if entry.micro { set.source(Grid::Micro, &entry.name).map(inline) } else { None },
            })
        })
        .collect();
    let families: Vec<Value> = Family::ALL
        .iter()
        .map(|family| json!({ "id": family.id(), "label": family.label() }))
        .collect();
    let data = json!({
        "families": families,
        "icons": icons,
        "theme": { "light": light, "dark": dark },
        "stroke": svg::STROKE,
    });
    let encoded = serde_json::to_string(&data)
        .unwrap_or_else(|_| "null".into())
        .replace("</", "<\\/")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    Ok(TEMPLATE.replace(DATA_SLOT, &encoded))
}
