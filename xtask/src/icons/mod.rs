mod page;
mod picks;
mod sheet;
mod svg;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::source::{files, relative};
use picks::Picks;
use svg::Grid;

pub const DIR: &str = "app/assets/icons";
const REGISTRY: &str = "app/assets/icons/icons.toml";
const MODULE: &str = "app/src/ui/icons.ts";
const PAGE: &str = "docs/icons/index.html";
const APP_SOURCES: &str = "app/src";
const USAGE: &str = "usage: cargo xtask icons [write | check | sheet [<name>|<file.svg>]...]";

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    Window,
    Navigation,
    Action,
    Object,
    Ai,
    Status,
}

impl Family {
    pub const ALL: [Family; 6] = [
        Family::Window,
        Family::Navigation,
        Family::Action,
        Family::Object,
        Family::Ai,
        Family::Status,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Family::Window => "window",
            Family::Navigation => "navigation",
            Family::Action => "action",
            Family::Object => "object",
            Family::Ai => "ai",
            Family::Status => "status",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Family::Window => "Windows and panels",
            Family::Navigation => "Navigation and direction",
            Family::Action => "Actions",
            Family::Object => "Objects",
            Family::Ai => "Agents and models",
            Family::Status => "Status",
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub name: String,
    pub meaning: String,
    pub family: Family,
    #[serde(default)]
    pub micro: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Registry {
    #[serde(default, rename = "icon")]
    icons: Vec<Entry>,
}

pub struct Set {
    pub entries: Vec<Entry>,
    registry: String,
    pub files: BTreeMap<(Grid, String), String>,
}

impl Set {
    pub fn load(root: &Path) -> Result<Self> {
        let registry = fs::read_to_string(root.join(REGISTRY))
            .with_context(|| format!("reading {REGISTRY}"))?;
        let parsed: Registry =
            toml::from_str(&registry).with_context(|| format!("parsing {REGISTRY}"))?;
        let mut files = BTreeMap::new();
        for (grid, dir) in [
            (Grid::Standard, root.join(DIR)),
            (Grid::Micro, root.join(DIR).join("micro")),
        ] {
            for (name, source) in read_dir(&dir)? {
                files.insert((grid, name), source);
            }
        }
        Ok(Set {
            entries: parsed.icons,
            registry,
            files,
        })
    }

    pub fn source(&self, grid: Grid, name: &str) -> Option<&str> {
        self.files.get(&(grid, name.to_owned())).map(String::as_str)
    }

    fn registry_line(&self, name: &str) -> usize {
        let needle = format!("name = \"{name}\"");
        self.registry
            .lines()
            .position(|line| line.trim() == needle)
            .map_or(1, |index| index + 1)
    }
}

fn read_dir(dir: &Path) -> Result<BTreeMap<String, String>> {
    let mut files = BTreeMap::new();
    let Ok(listing) = fs::read_dir(dir) else {
        return Ok(files);
    };
    for item in listing {
        let path = item?.path();
        if path.extension().is_none_or(|ext| ext != "svg") {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        let source =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        files.insert(name.to_owned(), source);
    }
    Ok(files)
}

pub fn file_path(grid: Grid, name: &str) -> String {
    match grid {
        Grid::Standard => format!("{DIR}/{name}.svg"),
        Grid::Micro => format!("{DIR}/micro/{name}.svg"),
    }
}

fn kebab(name: &str) -> bool {
    !name.is_empty()
        && name.split('-').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
        && name.starts_with(|c: char| c.is_ascii_lowercase())
}

fn camel(name: &str) -> String {
    let mut out = String::new();
    for (index, part) in name.split('-').enumerate() {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            if index == 0 {
                out.push(first);
            } else {
                out.push(first.to_ascii_uppercase());
            }
            out.extend(chars);
        }
    }
    out
}

fn key(name: &str) -> String {
    if name.contains('-') {
        format!("\"{name}\"")
    } else {
        name.to_owned()
    }
}

pub fn module(entries: &[Entry]) -> String {
    let mut names: Vec<&Entry> = entries.iter().collect();
    names.sort_by(|a, b| a.name.cmp(&b.name));
    let mut out = String::new();
    for entry in &names {
        out.push_str(&format!(
            "import {} from \"../../assets/icons/{}.svg\";\n",
            camel(&entry.name),
            entry.name
        ));
    }
    for entry in names.iter().filter(|entry| entry.micro) {
        out.push_str(&format!(
            "import {} from \"../../assets/icons/micro/{}.svg\";\n",
            camel(&format!("micro-{}", entry.name)),
            entry.name
        ));
    }
    out.push_str("\nexport const icons = {\n");
    for entry in &names {
        let ident = camel(&entry.name);
        let key = key(&entry.name);
        if key == ident {
            out.push_str(&format!("  {ident},\n"));
        } else {
            out.push_str(&format!("  {key}: {ident},\n"));
        }
    }
    out.push_str("};\n\nexport const microIcons = {\n");
    for entry in names.iter().filter(|entry| entry.micro) {
        out.push_str(&format!(
            "  {}: {},\n",
            key(&entry.name),
            camel(&format!("micro-{}", entry.name))
        ));
    }
    out.push_str("};\n\nexport type IconName = keyof typeof icons;\nexport type MicroIconName = keyof typeof microIcons;\n");
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SetRule {
    Name,
    Meaning,
    Missing,
    Unregistered,
    Duplicate,
    Unused,
    State,
    Motion,
}

impl SetRule {
    fn id(self) -> &'static str {
        match self {
            SetRule::Name => "icon-name",
            SetRule::Meaning => "icon-meaning",
            SetRule::Missing => "icon-missing",
            SetRule::Unregistered => "icon-unregistered",
            SetRule::Duplicate => "icon-duplicate",
            SetRule::Unused => "icon-unused",
            SetRule::State => "icon-state",
            SetRule::Motion => "icon-motion",
        }
    }

    fn advice(self) -> &'static str {
        match self {
            SetRule::Name => {
                "Icon names are kebab-case, unique, and name the meaning, not the shape"
            }
            SetRule::Meaning => {
                "Every icon states one short, unique meaning in English; if two entries mean the same thing, keep one glyph"
            }
            SetRule::Missing => {
                "Add the SVG master for the registered icon, or remove the entry (set `micro = false` when there is no 12 px master)"
            }
            SetRule::Unregistered => {
                "Register the file in app/assets/icons/icons.toml after the owner approves it (see .agents/skills/design-icon), or delete it"
            }
            SetRule::Duplicate => {
                "Two icons draw the same picture; one glyph has one meaning, so merge them into one entry"
            }
            SetRule::Unused => {
                "No call site in app/src uses this icon; wire it up or remove it from the registry and delete its files"
            }
            SetRule::State => {
                "An on-state is `<base>-on`: the base icon's drawing plus one filled region, so register the base icon too"
            }
            SetRule::Motion => {
                "The parts of a moving icon together draw its still one, and the 16 grid cuts what lies outside; copy the changed marks into them, and draw a part where it fits and move it"
            }
        }
    }
}

fn report(path: &str, line: Option<usize>, id: &str, detail: &str, advice: &str) -> String {
    match line {
        Some(line) => format!("{path}:{line}: {detail} [{id}]. {advice}"),
        None => format!("{path}: {detail} [{id}]. {advice}"),
    }
}

pub fn file_problems(name: &str, grid: Grid, source: &str) -> Vec<String> {
    judge(&file_path(grid, name), name, grid, source)
}

fn judge(path: &str, name: &str, grid: Grid, source: &str) -> Vec<String> {
    let mut found = svg::validate(source, grid, svg::Variant::of(name));
    match svg::ink_bounds(source, grid) {
        Ok(bounds) => {
            found.extend(svg::bounds_finding(bounds, grid));
            found.extend(svg::center_finding(bounds, grid));
        }
        Err(error) => found.push(svg::Finding {
            rule: svg::Rule::Parse,
            detail: error,
        }),
    }
    match svg::phase_findings(source) {
        Ok(items) => found.extend(items),
        Err(error) => found.push(svg::Finding {
            rule: svg::Rule::Parse,
            detail: error,
        }),
    }
    found
        .into_iter()
        .map(|item| report(path, None, item.rule.id(), &item.detail, item.rule.advice()))
        .collect()
}

pub fn problems(set: &Set, app_sources: &str) -> Vec<String> {
    let mut out = Vec::new();
    let names = registry_problems(set, app_sources, &mut out);
    file_set_problems(set, &names, &mut out);
    for ((grid, name), source) in &set.files {
        out.extend(file_problems(name, *grid, source));
    }
    out
}

fn set_problem(
    out: &mut Vec<String>,
    line: Option<usize>,
    path: &str,
    rule: SetRule,
    detail: String,
) {
    out.push(report(path, line, rule.id(), &detail, rule.advice()));
}

fn registry_problems<'s>(
    set: &'s Set,
    app_sources: &str,
    out: &mut Vec<String>,
) -> BTreeSet<&'s str> {
    let mut names = BTreeSet::new();
    let mut meanings: HashMap<&str, &str> = HashMap::new();
    for entry in &set.entries {
        let line = Some(set.registry_line(&entry.name));
        if !kebab(&entry.name) {
            set_problem(
                out,
                line,
                REGISTRY,
                SetRule::Name,
                format!("`{}` is not kebab-case", entry.name),
            );
        }
        if !names.insert(entry.name.as_str()) {
            set_problem(
                out,
                line,
                REGISTRY,
                SetRule::Name,
                format!("`{}` is registered twice", entry.name),
            );
        }
        let meaning = entry.meaning.trim();
        if meaning.is_empty() || !meaning.is_ascii() {
            set_problem(
                out,
                line,
                REGISTRY,
                SetRule::Meaning,
                format!("`{}` has no meaning in English", entry.name),
            );
        } else if let Some(other) = meanings.insert(meaning, entry.name.as_str()) {
            set_problem(
                out,
                line,
                REGISTRY,
                SetRule::Meaning,
                format!(
                    "`{}` repeats the meaning of `{other}` ({meaning})",
                    entry.name
                ),
            );
        }
        if set.source(Grid::Standard, &entry.name).is_none() {
            set_problem(
                out,
                line,
                &file_path(Grid::Standard, &entry.name),
                SetRule::Missing,
                format!(
                    "`{}` is registered but its 16 px master is missing",
                    entry.name
                ),
            );
        }
        if entry.micro && set.source(Grid::Micro, &entry.name).is_none() {
            set_problem(
                out,
                line,
                &file_path(Grid::Micro, &entry.name),
                SetRule::Missing,
                format!(
                    "`{}` declares `micro = true` but its 12 px master is missing",
                    entry.name
                ),
            );
        }
        if let Some(base) = entry.name.strip_suffix("-on")
            && !set.entries.iter().any(|other| other.name == base)
        {
            set_problem(
                out,
                line,
                REGISTRY,
                SetRule::State,
                format!(
                    "`{}` is an on-state of `{base}`, which is not registered",
                    entry.name
                ),
            );
        }
        if !app_sources.contains(&format!("\"{}\"", entry.name)) {
            set_problem(
                out,
                line,
                REGISTRY,
                SetRule::Unused,
                format!("`{}` is never referenced", entry.name),
            );
        }
    }
    names
}

fn file_set_problems(set: &Set, names: &BTreeSet<&str>, out: &mut Vec<String>) {
    let micro: BTreeSet<&str> = set
        .entries
        .iter()
        .filter(|entry| entry.micro)
        .map(|entry| entry.name.as_str())
        .collect();
    let mut prints: BTreeMap<(Grid, u64), &str> = BTreeMap::new();
    for ((grid, name), source) in &set.files {
        let registered = match grid {
            Grid::Standard => names.contains(name.as_str()),
            Grid::Micro => micro.contains(name.as_str()),
        };
        if !registered {
            set_problem(
                out,
                None,
                &file_path(*grid, name),
                SetRule::Unregistered,
                format!(
                    "`{name}` has no registry entry{}",
                    if *grid == Grid::Micro {
                        " with `micro = true`"
                    } else {
                        ""
                    }
                ),
            );
        }
        if !kebab(name) {
            set_problem(
                out,
                None,
                &file_path(*grid, name),
                SetRule::Name,
                format!("`{name}` is not kebab-case"),
            );
        }
        if let Ok(print) = svg::fingerprint(source, *grid)
            && let Some(other) = prints.insert((*grid, print), name.as_str())
        {
            set_problem(
                out,
                None,
                &file_path(*grid, name),
                SetRule::Duplicate,
                format!("`{name}` draws the same picture as `{other}`"),
            );
        }
    }
}

fn app_sources(root: &Path) -> Result<String> {
    let mut text = String::new();
    for path in files(
        &root.join(APP_SOURCES),
        &[root.join(MODULE), root.join(picks::MODULE)],
    ) {
        if path
            .extension()
            .is_some_and(|ext| ext == "ts" || ext == "tsx")
        {
            text.push_str(
                &fs::read_to_string(&path)
                    .with_context(|| format!("reading {}", path.display()))?,
            );
            text.push('\n');
        }
    }
    Ok(text)
}

fn outputs(root: &Path, set: &Set, picks: &Picks) -> Result<[(PathBuf, String); 3]> {
    Ok([
        (root.join(MODULE), module(&set.entries)),
        (root.join(picks::MODULE), picks.module()),
        (root.join(PAGE), page::render(root, set)?),
    ])
}

pub fn check(root: &Path) -> Result<Vec<String>> {
    let set = Set::load(root)?;
    let picks = Picks::load(root)?;
    let mut found = problems(&set, &app_sources(root)?);
    let names = set.entries.iter().map(|entry| entry.name.as_str());
    found.extend(picks.problems(&names.collect()));
    found.extend(picks.stale_motions(&set.files));
    for (path, expected) in outputs(root, &set, &picks)? {
        if fs::read_to_string(&path).ok().as_ref() != Some(&expected) {
            found.push(format!(
                "{}: generated from {REGISTRY} and the SVG files, and it is stale [icon-generated]. Run `cargo xtask icons`; never edit it by hand",
                relative(root, &path)
            ));
        }
    }
    Ok(found)
}

pub fn check_step(root: &Path) -> Result<bool> {
    let problems = check(root)?;
    for problem in &problems {
        eprintln!("{problem}");
    }
    if problems.is_empty() {
        println!("check-icons: ok");
    } else {
        eprintln!(
            "check-icons: {} problem(s); see docs/ICONS.md and .agents/skills/design-icon",
            problems.len()
        );
    }
    Ok(problems.is_empty())
}

fn write(root: &Path) -> Result<bool> {
    let set = Set::load(root)?;
    let picks = Picks::load(root)?;
    for (path, text) in outputs(root, &set, &picks)? {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, text)?;
    }
    println!(
        "icons: wrote {MODULE}, {} and {PAGE} from {} icons and {} picks",
        picks::MODULE,
        set.entries.len(),
        picks.entries.len()
    );
    Ok(true)
}

pub fn run(root: &Path, mut args: impl Iterator<Item = String>) -> Result<bool> {
    match args.next().as_deref() {
        None | Some("write") => write(root),
        Some("check") => check_step(root),
        Some("sheet") => sheet::run(root, args.collect()),
        Some(other) => bail!("unknown icons command `{other}`; {USAGE}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = "<path d=\"M3 8.125h10\"/>";
    const CROSS: &str = "<path d=\"M8.125 3v10\"/>";

    fn entry(name: &str, meaning: &str, micro: bool) -> Entry {
        Entry {
            name: name.to_owned(),
            meaning: meaning.to_owned(),
            family: Family::Action,
            micro,
        }
    }

    fn set(entries: Vec<Entry>, files: &[(Grid, &str, &str)]) -> Set {
        let registry = entries
            .iter()
            .map(|entry| format!("[[icon]]\nname = \"{}\"\n", entry.name))
            .collect();
        Set {
            entries,
            registry,
            files: files
                .iter()
                .map(|(grid, name, body)| {
                    (
                        (*grid, (*name).to_owned()),
                        format!("{}{body}</svg>", grid.header()),
                    )
                })
                .collect(),
        }
    }

    fn ids(found: &[String]) -> Vec<&str> {
        found
            .iter()
            .filter_map(|line| {
                line.split_once(" [")
                    .and_then(|(_, rest)| rest.split_once(']'))
            })
            .map(|(id, _)| id)
            .collect()
    }

    #[test]
    fn clean_set_passes() {
        let set = set(
            vec![entry("plus", "add", false), entry("close", "close", true)],
            &[
                (Grid::Standard, "plus", CROSS),
                (Grid::Standard, "close", LINE),
                (Grid::Micro, "close", "<path d=\"M3 6.125h6\"/>"),
            ],
        );
        assert_eq!(
            problems(&set, "icon=\"plus\" name=\"close\""),
            Vec::<String>::new()
        );
    }

    #[test]
    fn registry_and_files_stay_in_sync() {
        let set = set(
            vec![entry("plus", "add", true)],
            &[
                (Grid::Standard, "plus", CROSS),
                (Grid::Standard, "stray", LINE),
            ],
        );
        let found = problems(&set, "\"plus\"");
        assert_eq!(ids(&found), vec!["icon-missing", "icon-unregistered"]);
        assert!(
            found[0].starts_with("app/assets/icons/micro/plus.svg:2: "),
            "{}",
            found[0]
        );
        assert!(
            found[1].starts_with("app/assets/icons/stray.svg: "),
            "{}",
            found[1]
        );
    }

    #[test]
    fn names_and_meanings_are_checked() {
        let set = set(
            vec![
                entry("Plus", "add", false),
                entry("add", "add", false),
                entry("x", " ", false),
                entry("y", "添加", false),
            ],
            &[
                (Grid::Standard, "Plus", CROSS),
                (Grid::Standard, "add", LINE),
                (Grid::Standard, "x", "<path d=\"M4 4l8 8\"/>"),
                (Grid::Standard, "y", "<path d=\"M4 12l8 -8\"/>"),
            ],
        );
        let found = problems(&set, "\"Plus\" \"add\" \"x\" \"y\"");
        assert_eq!(
            ids(&found),
            vec![
                "icon-name",
                "icon-meaning",
                "icon-meaning",
                "icon-meaning",
                "icon-name"
            ]
        );
    }

    #[test]
    fn identical_drawings_and_unused_icons_are_reported() {
        let set = set(
            vec![
                entry("minus", "remove", false),
                entry("divider", "divide", false),
            ],
            &[
                (Grid::Standard, "minus", LINE),
                (Grid::Standard, "divider", LINE),
            ],
        );
        let found = problems(&set, "\"minus\"");
        assert_eq!(ids(&found), vec!["icon-unused", "icon-duplicate"]);
    }

    #[test]
    fn on_states_need_their_base_icon() {
        let accent = "<path d=\"M3 8.125h10\"/><path d=\"M6.5 6.5h3v3h-3z\" fill=\"black\" stroke=\"none\"/>";
        let paired = set(
            vec![
                entry("panel", "panel", false),
                entry("panel-on", "panel is open", false),
            ],
            &[
                (Grid::Standard, "panel", LINE),
                (Grid::Standard, "panel-on", accent),
            ],
        );
        assert_eq!(
            problems(&paired, "\"panel\" \"panel-on\""),
            Vec::<String>::new()
        );
        let orphan = set(
            vec![entry("panel-on", "panel is open", false)],
            &[(Grid::Standard, "panel-on", accent)],
        );
        assert_eq!(ids(&problems(&orphan, "\"panel-on\"")), vec!["icon-state"]);
    }

    #[test]
    fn blurred_strokes_are_reported() {
        let set = set(
            vec![entry("minus", "remove", false)],
            &[(Grid::Standard, "minus", "<path d=\"M3 8h10\"/>")],
        );
        assert_eq!(ids(&problems(&set, "\"minus\"")), vec!["icon-phase"]);
    }

    #[test]
    fn module_lists_both_grids() {
        let text = module(&[
            entry("new-chat", "new chat", false),
            entry("check", "chosen", true),
        ]);
        assert_eq!(
            text,
            "import check from \"../../assets/icons/check.svg\";\nimport newChat from \"../../assets/icons/new-chat.svg\";\nimport microCheck from \"../../assets/icons/micro/check.svg\";\n\nexport const icons = {\n  check,\n  \"new-chat\": newChat,\n};\n\nexport const microIcons = {\n  check: microCheck,\n};\n\nexport type IconName = keyof typeof icons;\nexport type MicroIconName = keyof typeof microIcons;\n"
        );
    }

    #[test]
    fn kebab_case() {
        for (name, ok) in [
            ("new-chat", true),
            ("a1", true),
            ("New", false),
            ("a--b", false),
            ("-a", false),
            ("1a", false),
        ] {
            assert_eq!(kebab(name), ok, "{name}");
        }
    }

    #[test]
    fn registry_parses_families() {
        let parsed: Registry = toml::from_str(
            "[[icon]]\nname = \"agent\"\nmeaning = \"agent\"\nfamily = \"ai\"\n\n[[icon]]\nname = \"check\"\nmeaning = \"chosen\"\nfamily = \"status\"\nmicro = true\n",
        )
        .unwrap();
        assert_eq!(parsed.icons[0].family, Family::Ai);
        assert!(!parsed.icons[0].micro);
        assert!(parsed.icons[1].micro);
        assert!(
            toml::from_str::<Registry>(
                "[[icon]]\nname = \"a\"\nmeaning = \"b\"\nfamily = \"shape\"\n"
            )
            .is_err()
        );
    }
}
