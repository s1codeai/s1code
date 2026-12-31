mod css;
mod html;
mod markdown;
mod rust;
mod script;
pub(crate) mod shell;
mod sql;
mod toml;
mod yaml;

use std::fmt;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use oxc_span::SourceType;

use crate::source::{LineIndex, files, relative};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Rust,
    Script(SourceType),
    Toml,
    Yaml,
    Sql,
    Shell,
    Html,
    Css,
    Markdown,
}

impl Lang {
    pub fn from_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" => {
                SourceType::from_path(path).ok().map(Lang::Script)
            }
            _ => Self::from_name(&extension),
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let script = |extension: &str| SourceType::from_extension(extension).ok().map(Lang::Script);
        match name {
            "rust" | "rs" => Some(Lang::Rust),
            "ts" | "typescript" => script("ts"),
            "tsx" => script("tsx"),
            "js" | "javascript" => script("js"),
            "jsx" => script("jsx"),
            "mjs" => script("mjs"),
            "cjs" => script("cjs"),
            "toml" => Some(Lang::Toml),
            "yaml" | "yml" => Some(Lang::Yaml),
            "sql" => Some(Lang::Sql),
            "sh" | "bash" | "shell" | "zsh" => Some(Lang::Shell),
            "html" | "htm" => Some(Lang::Html),
            "css" => Some(Lang::Css),
            "md" | "markdown" => Some(Lang::Markdown),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Lang::Rust => "rust",
            Lang::Script(kind) if kind.is_typescript() => "typescript",
            Lang::Script(_) => "javascript",
            Lang::Toml => "toml",
            Lang::Yaml => "yaml",
            Lang::Sql => "sql",
            Lang::Shell => "shell",
            Lang::Html => "html",
            Lang::Css => "css",
            Lang::Markdown => "markdown",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    Comment,
    Unparsable(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub offset: usize,
    pub lang: Lang,
    pub problem: Problem,
}

impl Hit {
    fn comment(offset: usize, lang: Lang) -> Self {
        Self {
            offset,
            lang,
            problem: Problem::Comment,
        }
    }

    fn comments(offsets: Vec<usize>, lang: Lang) -> Vec<Self> {
        offsets
            .into_iter()
            .map(|offset| Self::comment(offset, lang))
            .collect()
    }
}

pub fn scan(lang: Lang, source: &str) -> Vec<Hit> {
    let mut hits = match lang {
        Lang::Rust => Hit::comments(rust::scan(source), lang),
        Lang::Script(kind) => script::scan(source, kind),
        Lang::Toml => Hit::comments(toml::scan(source), lang),
        Lang::Yaml => Hit::comments(yaml::scan(source), lang),
        Lang::Sql => Hit::comments(sql::scan(source), lang),
        Lang::Shell => Hit::comments(shell::scan(source), lang),
        Lang::Html => html::scan(source),
        Lang::Css => Hit::comments(css::scan(source), lang),
        Lang::Markdown => markdown::scan(source),
    };
    hits.sort_by_key(|hit| hit.offset);
    hits
}

pub struct Finding {
    pub path: String,
    pub line: usize,
    pub col: usize,
    pub lang: Lang,
    pub problem: Problem,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Finding {
            path,
            line,
            col,
            lang,
            problem,
        } = self;
        let lang = lang.name();
        match problem {
            Problem::Comment => write!(f, "{path}:{line}:{col}: {lang} comment"),
            Problem::Unparsable(message) => {
                write!(f, "{path}:{line}:{col}: {lang} parse error: {message}")
            }
        }
    }
}

pub fn check(root: &Path) -> Result<Vec<Finding>> {
    let mut findings = Vec::new();
    for path in files(root, &[]) {
        let Some(lang) = Lang::from_path(&path) else {
            continue;
        };
        let source =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        let index = LineIndex::new(&source);
        let shown = relative(root, &path);
        for hit in scan(lang, &source) {
            let (line, col) = index.position(hit.offset);
            findings.push(Finding {
                path: shown.clone(),
                line,
                col,
                lang: hit.lang,
                problem: hit.problem,
            });
        }
    }
    Ok(findings)
}

pub fn run(root: &Path) -> Result<bool> {
    let findings = check(root)?;
    for finding in &findings {
        if finding.problem == Problem::Comment {
            println!(
                "{finding}: remove the comment; only tool directives like // @ts-expect-error are allowed"
            );
        } else {
            println!("{finding}");
        }
    }
    if findings.is_empty() {
        println!("check-comments: no comments found");
        Ok(true)
    } else {
        eprintln!("check-comments: {} finding(s)", findings.len());
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{Lang, check};

    #[test]
    fn languages_follow_extensions() {
        assert_eq!(Lang::from_path("a/b.rs".as_ref()), Some(Lang::Rust));
        assert_eq!(Lang::from_path("ci.YML".as_ref()), Some(Lang::Yaml));
        assert_eq!(Lang::from_path("data.json".as_ref()), None);
        assert_eq!(Lang::from_path("Cargo.lock".as_ref()), None);
        assert!(matches!(
            Lang::from_path("App.tsx".as_ref()),
            Some(Lang::Script(kind)) if kind.is_typescript() && kind.is_jsx()
        ));
    }

    #[test]
    fn walks_repository_and_reports_positions() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("target")).unwrap();
        fs::create_dir_all(root.join("gen")).unwrap();
        fs::create_dir_all(root.join(".github/workflows")).unwrap();
        fs::write(root.join(".gitignore"), "/gen\n").unwrap();
        fs::write(root.join("src/lib.rs"), "fn a() {}\n    // note\n").unwrap();
        fs::write(root.join("target/x.rs"), "// skipped\n").unwrap();
        fs::write(root.join("gen/y.rs"), "// ignored\n").unwrap();
        fs::write(root.join("data.json"), "{\"a\": \"// no\"}").unwrap();
        fs::write(root.join(".github/workflows/ci.yml"), "a: 1 # c\n").unwrap();
        let shown: Vec<String> = check(root)
            .unwrap()
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            shown,
            [
                ".github/workflows/ci.yml:1:6: yaml comment",
                "src/lib.rs:2:5: rust comment",
            ]
        );
    }
}
