use std::collections::{BTreeMap, BTreeSet};

use saphyr::{AnnotatedMapping, LoadableYamlNode, MarkedYaml, Scalar, YamlData};

pub const REQUIRED: [&str; 2] = ["en", "zh-CN"];

pub enum Text {
    Blank,
    Value(String),
    NotString,
}

pub struct Entry {
    pub line: usize,
    pub col: usize,
    pub values: BTreeMap<String, Text>,
}

#[derive(Default)]
pub struct Catalog {
    pub entries: BTreeMap<String, Entry>,
    pub problems: Vec<(usize, usize, String)>,
}

pub fn parse(text: &str) -> Catalog {
    let mut catalog = Catalog::default();
    let documents = match MarkedYaml::load_from_str(text) {
        Ok(documents) => documents,
        Err(error) => {
            let marker = error.marker();
            catalog.problems.push((
                marker.line(),
                marker.col() + 1,
                format!("invalid YAML: {}", error.info()),
            ));
            return catalog;
        }
    };
    let Some(YamlData::Mapping(root)) = documents.first().map(|document| &document.data) else {
        catalog
            .problems
            .push((1, 1, "expected a mapping of translation keys".to_owned()));
        return catalog;
    };
    let version = root
        .iter()
        .find(|(key, _)| text_of(key).as_deref() == Some("_version"));
    match version {
        Some((_, value)) if matches!(value.data, YamlData::Value(Scalar::Integer(2))) => {}
        Some((key, _)) => {
            let (line, col) = position(key);
            catalog
                .problems
                .push((line, col, "`_version` must be 2".to_owned()));
        }
        None => catalog
            .problems
            .push((1, 1, "missing `_version: 2`".to_owned())),
    }
    catalog.walk("", root);
    catalog
}

impl Catalog {
    fn walk(&mut self, prefix: &str, mapping: &AnnotatedMapping<'_, MarkedYaml<'_>>) {
        for (key_node, value) in mapping {
            let (line, col) = position(key_node);
            let Some(key) = text_of(key_node) else {
                self.problems
                    .push((line, col, "translation keys must be strings".to_owned()));
                continue;
            };
            if prefix.is_empty() && key == "_version" {
                continue;
            }
            let key = if prefix.is_empty() {
                key
            } else {
                format!("{prefix}.{key}")
            };
            let YamlData::Mapping(children) = &value.data else {
                self.problems.push((
                    line,
                    col,
                    format!("key \"{key}\" must map each locale (en, zh-CN) to its text"),
                ));
                continue;
            };
            let nested = children
                .values()
                .filter(|child| matches!(child.data, YamlData::Mapping(_)))
                .count();
            if nested == 0 {
                let values = children
                    .iter()
                    .map(|(locale, text)| {
                        let locale = text_of(locale).unwrap_or_default();
                        let text = match &text.data {
                            YamlData::Value(Scalar::String(text)) if text.trim().is_empty() => {
                                Text::Blank
                            }
                            YamlData::Value(Scalar::String(text)) => Text::Value(text.to_string()),
                            YamlData::Value(Scalar::Null) => Text::Blank,
                            _ => Text::NotString,
                        };
                        (locale, text)
                    })
                    .collect();
                self.entries.insert(key, Entry { line, col, values });
            } else if nested == children.len() {
                self.walk(&key, children);
            } else {
                self.problems.push((
                    line,
                    col,
                    format!("key \"{key}\" mixes locale texts with nested keys"),
                ));
            }
        }
    }
}

fn text_of(node: &MarkedYaml<'_>) -> Option<String> {
    match &node.data {
        YamlData::Value(Scalar::String(text)) => Some(text.to_string()),
        YamlData::Value(Scalar::Integer(number)) => Some(number.to_string()),
        YamlData::Value(Scalar::Boolean(flag)) => Some(flag.to_string()),
        YamlData::Representation(text, _, _) => Some(text.to_string()),
        _ => None,
    }
}

fn position(node: &MarkedYaml<'_>) -> (usize, usize) {
    (node.span.start.line(), node.span.start.col() + 1)
}

pub fn placeholders(text: &str) -> BTreeSet<&str> {
    let mut found = BTreeSet::new();
    let mut rest = text;
    while let Some(start) = rest.find("%{") {
        rest = &rest[start + 2..];
        let Some(end) = rest.find('}') else {
            break;
        };
        found.insert(&rest[..end]);
        rest = &rest[end + 1..];
    }
    found
}

#[cfg(test)]
mod tests {
    use super::{Text, parse, placeholders};

    #[test]
    fn reads_flat_and_nested_keys() {
        let catalog = parse(concat!(
            "_version: 2\n",
            "approval.run:\n",
            "  en: \"%{agent} wants to run a command\"\n",
            "  zh-CN: \"%{agent} 请求运行命令\"\n",
            "thread:\n",
            "  count:\n",
            "    one:\n",
            "      en: one thread\n",
            "      zh-CN: \"%{count} 个线程\"\n",
        ));
        assert!(catalog.problems.is_empty());
        let keys: Vec<&str> = catalog.entries.keys().map(String::as_str).collect();
        assert_eq!(keys, ["approval.run", "thread.count.one"]);
        let entry = &catalog.entries["approval.run"];
        assert_eq!((entry.line, entry.col), (2, 1));
        assert!(matches!(
            &entry.values["zh-CN"],
            Text::Value(text) if text == "%{agent} 请求运行命令"
        ));
    }

    #[test]
    fn reports_structural_problems() {
        let catalog = parse("_version: 1\nplain: text\n");
        let messages: Vec<&str> = catalog.problems.iter().map(|p| p.2.as_str()).collect();
        assert_eq!(
            messages,
            [
                "`_version` must be 2",
                "key \"plain\" must map each locale (en, zh-CN) to its text",
            ]
        );
        assert!(parse("a: [").problems[0].2.starts_with("invalid YAML"));
        assert_eq!(
            parse("a:\n  en: x\n").problems[0].2,
            "missing `_version: 2`"
        );
    }

    #[test]
    fn extracts_placeholders() {
        let found: Vec<&str> = placeholders("%{a} and %{b}, %{a} %{").into_iter().collect();
        assert_eq!(found, ["a", "b"]);
    }
}
