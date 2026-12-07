mod locale;
mod usage;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use oxc_span::SourceType;

use crate::source::{files, relative};
use locale::{Entry, REQUIRED, Text, placeholders};

const LOCALES: &str = "app/locales/app.yml";

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Problem {
    pub path: String,
    pub line: usize,
    pub col: usize,
    pub message: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Problem {
            path,
            line,
            col,
            message,
        } = self;
        write!(f, "{path}:{line}:{col}: {message}")
    }
}

struct Usage {
    path: String,
    line: usize,
    col: usize,
}

pub fn check(root: &Path) -> Result<Vec<Problem>> {
    let mut problems = Vec::new();
    let usages = scan_app(root, &mut problems)?;

    let locales_path = root.join(LOCALES);
    let Ok(text) = fs::read_to_string(&locales_path) else {
        problems.push(Problem {
            path: LOCALES.to_owned(),
            line: 1,
            col: 1,
            message: "translation file is missing".to_owned(),
        });
        problems.sort();
        return Ok(problems);
    };
    let catalog = locale::parse(&text);
    for (line, col, message) in catalog.problems {
        problems.push(catalog_problem(line, col, message));
    }
    check_missing_keys(&usages, &catalog.entries, &mut problems);
    for (key, entry) in &catalog.entries {
        check_entry(key, entry, &usages, &mut problems);
    }

    problems.sort();
    Ok(problems)
}

fn scan_app(root: &Path, problems: &mut Vec<Problem>) -> Result<BTreeMap<String, Vec<Usage>>> {
    let app = root.join("app");
    let mut usages: BTreeMap<String, Vec<Usage>> = BTreeMap::new();
    let helpers = app.join("src").join("i18n");
    for path in files(&app, &[app.join("ext")]) {
        let is_script = matches!(
            path.extension().and_then(|extension| extension.to_str()),
            Some("ts" | "tsx")
        );
        if !is_script {
            continue;
        }
        let source =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        let kind = SourceType::from_path(&path)
            .with_context(|| format!("unknown source type for {}", path.display()))?;
        let shown = relative(root, &path);
        let found = usage::scan(&source, kind, path.starts_with(&helpers));
        for problem in found.problems {
            problems.push(Problem {
                path: shown.clone(),
                line: problem.line,
                col: problem.col,
                message: problem.text,
            });
        }
        for key in found.keys {
            usages.entry(key.text).or_default().push(Usage {
                path: shown.clone(),
                line: key.line,
                col: key.col,
            });
        }
    }
    Ok(usages)
}

fn catalog_problem(line: usize, col: usize, message: String) -> Problem {
    Problem {
        path: LOCALES.to_owned(),
        line,
        col,
        message,
    }
}

fn check_missing_keys(
    usages: &BTreeMap<String, Vec<Usage>>,
    entries: &BTreeMap<String, Entry>,
    problems: &mut Vec<Problem>,
) {
    for (key, uses) in usages {
        if !entries.contains_key(key) {
            for usage in uses {
                problems.push(Problem {
                    path: usage.path.clone(),
                    line: usage.line,
                    col: usage.col,
                    message: format!("key \"{key}\" is missing from {LOCALES}"),
                });
            }
        }
    }
}

fn check_entry(
    key: &str,
    entry: &Entry,
    usages: &BTreeMap<String, Vec<Usage>>,
    problems: &mut Vec<Problem>,
) {
    let mut texts = Vec::new();
    for locale in REQUIRED {
        match entry.values.get(locale) {
            None => problems.push(catalog_problem(
                entry.line,
                entry.col,
                format!("key \"{key}\" has no {locale} text"),
            )),
            Some(Text::Blank) => problems.push(catalog_problem(
                entry.line,
                entry.col,
                format!("key \"{key}\" has an empty {locale} text"),
            )),
            Some(Text::NotString) => problems.push(catalog_problem(
                entry.line,
                entry.col,
                format!("key \"{key}\" has a {locale} value that is not a string"),
            )),
            Some(Text::Value(_)) => {}
        }
    }
    for (locale, value) in &entry.values {
        if let Text::Value(text) = value {
            texts.push((locale.as_str(), placeholders(text)));
        }
    }
    if let Some((first_locale, first)) = texts.first()
        && let Some((locale, other)) = texts.iter().find(|(_, set)| set != first)
    {
        problems.push(catalog_problem(
            entry.line,
            entry.col,
            format!(
                "key \"{key}\" has different placeholders: {first_locale} {} vs {locale} {}",
                show(first),
                show(other)
            ),
        ));
    }
    if !usages.contains_key(key) {
        problems.push(catalog_problem(
            entry.line,
            entry.col,
            format!("key \"{key}\" is not used by any t() or tn() call"),
        ));
    }
}

fn show(set: &BTreeSet<&str>) -> String {
    let names: Vec<String> = set.iter().map(|name| format!("%{{{name}}}")).collect();
    format!("[{}]", names.join(", "))
}

pub fn run(root: &Path) -> Result<bool> {
    if !root.join("app").is_dir() {
        println!("check-i18n: app/ does not exist yet, nothing to check");
        return Ok(true);
    }
    let problems = check(root)?;
    for problem in &problems {
        println!("{problem}");
    }
    if problems.is_empty() {
        println!("check-i18n: ok");
        Ok(true)
    } else {
        eprintln!("check-i18n: {} problem(s)", problems.len());
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::check;

    fn write(root: &Path, path: &str, text: &str) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn problems(root: &Path) -> Vec<String> {
        check(root)
            .unwrap()
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn clean_app_passes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(
            root,
            "app/locales/app.yml",
            concat!(
                "_version: 2\n",
                "approval.run:\n",
                "  en: \"%{agent} wants to run a command\"\n",
                "  zh-CN: \"%{agent} 请求运行命令\"\n",
                "thread.count.one:\n",
                "  en: \"%{count} thread\"\n",
                "  zh-CN: \"%{count} 个线程\"\n",
                "thread.count.other:\n",
                "  en: \"%{count} threads\"\n",
                "  zh-CN: \"%{count} 个线程\"\n",
            ),
        );
        write(
            root,
            "app/src/features/approval.tsx",
            concat!(
                "export const Approval = ({ agent, n }) => (\n",
                "  <Row title={t(\"approval.run\", { agent })}>\n",
                "    {tn(\"thread.count\", n, { count: n })}\n",
                "  </Row>\n",
                ");\n",
            ),
        );
        write(
            root,
            "app/src/i18n/plural.ts",
            "export const tn = (key: string, n: number) => t(n === 1 ? `${key}.one` : `${key}.other`);\n",
        );
        write(root, "app/ext/s1-native/gen.ts", "t(dynamic);\n");
        write(root, "app/node_modules/pkg/index.tsx", "<a>Hi</a>;\n");
        assert_eq!(problems(root), Vec::<String>::new());
    }

    #[test]
    fn reports_every_kind_of_problem() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(
            root,
            "app/locales/app.yml",
            concat!(
                "_version: 2\n",
                "used.ok:\n",
                "  en: Fine\n",
                "  zh-CN: 好\n",
                "no.zh:\n",
                "  en: Only English\n",
                "empty.en:\n",
                "  en: \"\"\n",
                "  zh-CN: 空\n",
                "mismatch:\n",
                "  en: \"%{agent} ran %{count}\"\n",
                "  zh-CN: \"%{agent} 运行了\"\n",
                "stale.key:\n",
                "  en: Old\n",
                "  zh-CN: 旧\n",
                "items.one:\n",
                "  en: one item\n",
                "  zh-CN: 一项\n",
            ),
        );
        write(
            root,
            "app/src/features/view.tsx",
            concat!(
                "export const V = ({ key }) => (\n",
                "  <View>\n",
                "    {t(\"used.ok\")}{t(\"no.zh\")}{t(\"empty.en\")}{t(\"mismatch\")}\n",
                "    {t(\"absent.key\")}{tn(\"items\", 2)}{t(key)}\n",
                "    <Input placeholder=\"Type here\" />\n",
                "    Plain text\n",
                "  </View>\n",
                ");\n",
            ),
        );
        assert_eq!(
            problems(root),
            [
                "app/locales/app.yml:5:1: key \"no.zh\" has no zh-CN text",
                "app/locales/app.yml:7:1: key \"empty.en\" has an empty en text",
                "app/locales/app.yml:10:1: key \"mismatch\" has different placeholders: en [%{agent}, %{count}] vs zh-CN [%{agent}]",
                "app/locales/app.yml:13:1: key \"stale.key\" is not used by any t() or tn() call",
                "app/src/features/view.tsx:4:8: key \"absent.key\" is missing from app/locales/app.yml",
                "app/src/features/view.tsx:4:26: key \"items.other\" is missing from app/locales/app.yml",
                "app/src/features/view.tsx:4:41: t() key must be a string literal",
                "app/src/features/view.tsx:5:24: user-facing text in `placeholder` attribute: \"Type here\". Use t(key) with entries in both en and zh-CN.",
                "app/src/features/view.tsx:6:5: user-facing text in JSX: \"Plain text\". Use t(key) with entries in both en and zh-CN.",
            ]
        );
    }

    #[test]
    fn missing_translation_file_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "app/App.tsx", "export {};\n");
        assert_eq!(
            problems(dir.path()),
            ["app/locales/app.yml:1:1: translation file is missing"]
        );
    }
}
