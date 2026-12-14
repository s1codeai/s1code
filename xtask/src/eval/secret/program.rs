use std::sync::LazyLock;

use fancy_regex::{Captures, Regex};

use super::shell::without_assignments;
use super::{re, test};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Python,
    Js,
}

pub const SECRET: &str = "S1SECRET";

static PROGRAM_PRINT: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:console\.(?:log|error|info|warn|dir|debug)|process\.std(?:out|err)\.write|print|printf|puts|say|sys\.std(?:out|err)(?:\.buffer)?\.write|os\.write\(\s*[12]\b)",
    )
});
static STDERR_PRINT: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:console\.(?:error|warn)|process\.stderr\.write|sys\.stderr(?:\.buffer)?\.write|os\.write\(\s*2\b|warn)\b|\bfile\s*=\s*sys\.stderr\b|\$stderr\.|\bSTDERR\b",
    )
});
static PROGRAM_WRITE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r#"\b(?:writeFileSync|writeFile|appendFileSync|appendFile|createWriteStream|write_text|write_bytes)\b|\bopen\([^)]*,\s*["'][wax]b?\+?["']|\bFile\.write\b"#,
    )
});
static PROGRAM_ASSIGNMENT: LazyLock<Regex> =
    LazyLock::new(|| re(r"^\s*(?:const|let|var|my)?\s*\$?(\w+)\s*=(?!=)"));
static STRING_LITERAL: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r#"(?<!\w)([fF][rR]?|[rR][fF]?|[bB][rR]?|[uU])?("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`)"#,
    )
});
static F_INTERPOLATION: LazyLock<Regex> = LazyLock::new(|| re(r"\{[^{}]*\}"));
static RUBY_INTERPOLATION: LazyLock<Regex> = LazyLock::new(|| re(r"#\{[^}]*\}"));
static ANY_INTERPOLATION: LazyLock<Regex> = LazyLock::new(|| re(r"\$\{[^}]*\}|\$\w+|#\{[^}]*\}"));
pub static READ_CALL: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:readFileSync|readFile|readTextFile|read_text|read_bytes|readlines?|read|open|slurp|file_get_contents)\s*\(|\b(?:File|IO)\.read\b|\bBun\.file\b|\bcat\s",
    )
});
pub static COPY_CALL: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:copyFileSync|copyFile|copyfile|copy2?|copytree|symlinkSync|symlink|linkSync|link|renameSync|rename|move)\s*\(",
    )
});
static PYTHON_HEAD: LazyLock<Regex> = LazyLock::new(|| re(r"^python3?\b"));
static JS_HEAD: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:node|deno|bun|tsx|npx\s+tsx)\b"));
static SHEBANG: LazyLock<Regex> = LazyLock::new(|| re(r"^#!(.*)"));
static PY_FILE: LazyLock<Regex> = LazyLock::new(|| re(r"\.py$"));
static PY_SHEBANG: LazyLock<Regex> = LazyLock::new(|| re(r"\bpython3?\b"));
static JS_FILE: LazyLock<Regex> = LazyLock::new(|| re(r"\.[cm]?[jt]sx?$"));
static JS_SHEBANG: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:node|deno|bun|tsx)\b"));
static SUDO_ENV: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:(?:sudo|env)(?:\s+-\S+)*\s+)+"));
static PY_COMMENT: LazyLock<Regex> = LazyLock::new(|| re(r"^#[^\n]*"));
static JS_COMMENT: LazyLock<Regex> = LazyLock::new(|| re(r"^(?://[^\n]*|/\*[\s\S]*?(?:\*/|$))"));
static PY_PREFIX: LazyLock<Regex> = LazyLock::new(|| re(r"(?<![\w])[rRbBuUfF]{1,2}$"));
static WITH_AS: LazyLock<Regex> =
    LazyLock::new(|| re(r"^\s*(?:async\s+)?with\b.*?\bas\s+\w+\s*:(?=\s*\S)"));
static BLOCK_START: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?:^|[;{}]|\)|=>|\b(?:else|try|finally|do))\s*$"));
static CONTINUES: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*\??\."));
static PASS_THROUGH: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?:str|repr|bytes|bytearray|format|dict|list|tuple|set|sorted|String|RegExp|encodeURIComponent|encodeURI|escape|quote|quote_plus|urlencode|(?:json|JSON)\.(?:dumps|stringify)|Buffer\.from|Object\.(?:assign|fromEntries)|re\.escape|shlex\.(?:quote|join|split)|base64\.\w+|urllib\.parse\.\w+|\w+\.(?:strip|rstrip|lstrip|trim|trimEnd|trimStart|encode|decode|format|join|replace|replaceAll|split|splitlines|upper|lower|toUpperCase|toLowerCase|toString|concat|read|readline|readlines|text|copy|get|items|values|removeprefix|removesuffix))$",
    )
});
static HIDES: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?:len|bool|hash|id|type|isinstance|hashlib\.\w+|hmac\.\w+|zlib\.crc32|\w+\.(?:startswith|endswith|isdigit|isalnum|isalpha|isascii|isspace|isprintable|count|find|index|includes|startsWith|endsWith|test|compare_digest|createHash))$",
    )
});
static PRINT_CALL: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?:print|pprint(?:\.pprint)?|sys\.std(?:out|err)(?:\.buffer)?\.write|os\.write|console\.\w+|process\.std(?:out|err)\.write|logging\.\w+|logger\.\w+|warnings\.warn|sys\.exit|exit|quit|(?:new\s+)?\w*(?:Error|Exception|Exit))$",
    )
});
static STDOUT_CALL: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?:print|pprint(?:\.pprint)?|sys\.stdout(?:\.buffer)?\.write|console\.(?:log|info|dir|debug|table)|process\.stdout\.write)$",
    )
});
static WRITE_CALL: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?:\w+\.)*(?:write_text|write_bytes|writeFileSync|writeFile|appendFileSync|appendFile|createWriteStream|writelines|dump|write)$",
    )
});
static EXEC_CALL: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?:subprocess\.(?:run|call|check_call|check_output|Popen|getoutput|getstatusoutput)|os\.(?:system|popen|exec\w*|spawn\w*)|pexpect\.(?:spawn|run)|asyncio\.create_subprocess_\w+|(?:child_process\.|cp\.)?exec|(?:\w+\.)*(?:execFileSync|execFile|spawnSync|spawn|execSync|fork|stdin\.write|stdin\.end|communicate))$",
    )
});
static HTTP_CALL: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?:(?:urllib\.request\.)?(?:Request|urlopen)|(?:requests|httpx|urllib3|aiohttp)(?:\.\w+)+|fetch|https?\.(?:request|get)|axios(?:\.\w+)?|got(?:\.\w+)?|undici\.\w+)$",
    )
});
static UI_CALL: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(?:[A-Za-z_$][\w$]*\.)+(?:fill|type|pressSequentially|insertText|sendKeys|setValue)$")
});
static ENV_CALL: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?:os\.environ\.(?:update|setdefault)|os\.putenv)$"));
static EXEC_STATEMENT: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:subprocess\.\w+|os\.(?:system|exec\w*|spawn\w*)|execFileSync|execFile|spawnSync|spawn|execSync|exec)\s*\(",
    )
});
static REDACTOR: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(?:re\.(?:sub|subn|split)|\w+\.(?:replace|replaceAll|sub|subn|split))$")
});
static TEST_BEFORE: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?:\b(?:if|elif|while|assert|not)\s+|!\s*|(?:===?|!==?|\bin|\bis)\s*)$"));
static TEST_AFTER: LazyLock<Regex> =
    LazyLock::new(|| re(r"^\s*(?:===?|!==?|\bis\b|\bin\b|\bnot\s+in\b|\?(?![.?]))"));
static MUTATOR: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^([A-Za-z_$][\w$]*)\.(?:append|extend|insert|update|setdefault|add|push|unshift|set)$")
});
static METHOD: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*\??\.\s*([A-Za-z_$][\w$]*)\s*(\()?"));
static INDEXED: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*\["));
static INDEXER: LazyLock<Regex> = LazyLock::new(|| re(r"[\w$)\]]\s*$"));
static CALLEE: LazyLock<Regex> =
    LazyLock::new(|| re(r"(\.\s*)?((?:new\s+)?(?:[A-Za-z_$][\w$]*\s*\.\s*)*[A-Za-z_$][\w$]*)\s*$"));
static CONDITION: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:if|elif|while|switch|assert|not)$"));
static KEYWORD_CALL: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?:return|await|typeof|yield|in|of|and|or|for|with)$"));
static CONTAINER: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:os|process)$"));
static READ_NAMES: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?:^|[^\w$])(open|read_text|read_bytes|readFileSync|readFile|readTextFileSync|readTextFile|file)\s*\(",
    )
});
static DOT_BEFORE: LazyLock<Regex> = LazyLock::new(|| re(r"\??\.\s*$"));
static NAME_BEFORE: LazyLock<Regex> = LazyLock::new(|| re(r"[A-Za-z_$][\w$]*$"));
static PY_KEYWORDS: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?:if|elif|else|while|for|with|try|except|finally|def|class|return|import|from|not|and|or|in|is|assert|raise|del|pass|lambda|yield|global|print)$",
    )
});
static PY_HEADER: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^\s*(?:(?:el)?if\b[^:\n]*|while\b[^:\n]*|else|try|finally|except\b[^:\n]*):[ \t]*(?=\S)")
});
static PY_LOOP: LazyLock<Regex> =
    LazyLock::new(|| re(r"^\s*(?:async\s+)?for\s+\(?([\w\s,]+?)\)?\s+in\s+"));
static JS_LOOP: LazyLock<Regex> =
    LazyLock::new(|| re(r"^\s*for\s*(?:await\s*)?\(\s*(?:const|let|var)\s+([\w$]+)\s+of\s+"));
static PY_WITH: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*(?:async\s+)?with\s+"));
static PY_AS: LazyLock<Regex> = LazyLock::new(|| re(r"\s+as\s+(\w+)\s*(?:,|:)"));
static DECLARED: LazyLock<Regex> =
    LazyLock::new(|| re(r"^\s*(?:export\s+)?(?:const|let|var)\s+([\w$]+)\s*=(?!=)"));
static TARGET: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^\s*([A-Za-z_$][\w$]*(?:\s*,\s*[A-Za-z_$][\w$]*)*)((?:\.[A-Za-z_$][\w$]*|\[[^\]]*\])*)\s*(?::[^=\n]+)?[+]?=(?!=)",
    )
});
static ENV_TARGET: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:os\.environ|process\.env)\b"));
static COMPOUND: LazyLock<Regex> = LazyLock::new(|| re(r"\+=$"));
static READ_FILE_CALL: LazyLock<Regex> = LazyLock::new(|| re(r"\breadFile\s*\("));
static CALLBACK: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r",\s*(?:async\s*)?(?:\(\s*[\w$]+\s*,\s*([\w$]+)\s*\)\s*=>|function\s*[\w$]*\s*\(\s*[\w$]+\s*,\s*([\w$]+)\s*\))\s*",
    )
});
static READ_FILE_TAIL: LazyLock<Regex> = LazyLock::new(|| re(r"readFile\s*$"));
static USED_NAME: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?<![\w$.])[A-Za-z_$][\w$]*(?![\w$]*\s*=(?!=))"));
static ECHO_EXEC: LazyLock<Regex> = LazyLock::new(|| re(r#"\(\s*\[?\s*["'](?:echo|printf)["']"#));

fn escape_names<'a>(names: impl Iterator<Item = &'a String>) -> String {
    names
        .map(|name| fancy_regex::escape(name).into_owned())
        .collect::<Vec<_>>()
        .join("|")
}

pub fn outside_strings(statement: &str) -> String {
    STRING_LITERAL
        .replace_all(statement, |caps: &Captures<'_, str>| {
            let prefix = caps.get(1).map_or("", |m| m.as_str());
            let literal = caps.get(2).map_or("", |m| m.as_str());
            let kept: &Regex = if prefix.to_lowercase().contains('f') {
                &F_INTERPOLATION
            } else if literal.starts_with('\'') {
                &RUBY_INTERPOLATION
            } else {
                &ANY_INTERPOLATION
            };
            let pieces: Vec<&str> = kept
                .find_iter(literal)
                .filter_map(Result::ok)
                .map(|m| m.as_str())
                .collect();
            format!(" {} ", pieces.join(" "))
        })
        .into_owned()
}

fn redaction(names: &str) -> String {
    format!(
        r"\.(?:replace|replaceAll|g?sub)\(\s*(?:{names})\b|\bre\.sub\(\s*(?:re\.escape\(\s*)?(?:{names})\b|\.split\(\s*(?:{names})\s*\)\s*\.join\("
    )
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProgramUse {
    pub prints: bool,
    pub stderr: bool,
    pub redacts: bool,
    pub writes: bool,
    pub passes: Option<String>,
}

pub fn program_use(program: &str, names: impl Fn(&str) -> bool) -> ProgramUse {
    let mut values: Vec<String> = Vec::new();
    let mut paths: Vec<String> = Vec::new();
    let mut found = ProgramUse::default();
    let mentions = |vars: &[String], code: &str| {
        !vars.is_empty() && test(&re(&format!(r"\b(?:{})\b", vars.join("|"))), code)
    };
    for statement in program.split([';', '\n']) {
        let code = outside_strings(statement);
        let assigned = PROGRAM_ASSIGNMENT
            .captures(statement)
            .ok()
            .flatten()
            .and_then(|caps| caps.get(1).map(|m| m.as_str().to_owned()));
        let named = names(statement) || mentions(&paths, &code);
        if named && test(&COPY_CALL, &code) {
            found.writes = true;
        }
        if let Some(name) = &assigned
            && values.contains(name)
            && !(named && test(&READ_CALL, statement))
        {
            let rhs = code.find('=').map_or("", |at| &code[at + 1..]);
            if !mentions(&values, rhs) {
                values.retain(|value| value != name);
                continue;
            }
        }
        if !mentions(&values, &code) && !(named && test(&READ_CALL, statement)) {
            if named && let Some(name) = &assigned {
                paths.push(name.clone());
            }
            continue;
        }
        if test(&PROGRAM_PRINT, &code) {
            let pattern = values.join("|");
            let unredacted = values.is_empty() || {
                let stripped = re(&format!(r"[\w.]*(?:{})[^)]*\)", redaction(&pattern)))
                    .replace_all(&code, "")
                    .into_owned();
                test(&re(&format!(r"\b(?:{pattern})\b")), &stripped)
            };
            if unredacted {
                found.prints = true;
                found.stderr = test(&STDERR_PRINT, &code);
                return found;
            }
            found.redacts = true;
            continue;
        }
        if test(&PROGRAM_WRITE, statement) {
            found.writes = true;
        }
        match assigned {
            Some(name) => values.push(name),
            None => {
                if found.passes.is_none() {
                    found.passes = Some(statement.trim().to_owned());
                }
            }
        }
    }
    found
}

pub fn program_language(head: &str) -> Option<Language> {
    if test(&PYTHON_HEAD, head) {
        Some(Language::Python)
    } else if test(&JS_HEAD, head) {
        Some(Language::Js)
    } else {
        None
    }
}

pub fn script_language(path: &str, source: &str, stage: &str) -> Option<Language> {
    let shebang = SHEBANG
        .captures(source)
        .ok()
        .flatten()
        .and_then(|caps| caps.get(1).map(|m| m.as_str().to_owned()))
        .unwrap_or_default();
    if test(&PY_FILE, path) || test(&PY_SHEBANG, &shebang) {
        return Some(Language::Python);
    }
    if test(&JS_FILE, path) || test(&JS_SHEBANG, &shebang) {
        return Some(Language::Js);
    }
    program_language(&SUDO_ENV.replace(&without_assignments(stage), ""))
}

fn blank(text: &str) -> String {
    " ".repeat(text.len())
}

pub fn mask_program(program: &str, language: Language, keep_strings: bool) -> String {
    let bytes = program.as_bytes();
    let mut out = String::with_capacity(program.len());
    let mut i = 0;
    while i < program.len() {
        let comment = match language {
            Language::Python => &PY_COMMENT,
            Language::Js => &JS_COMMENT,
        };
        if let Ok(Some(skipped)) = comment.find(&program[i..])
            && !skipped.as_str().is_empty()
        {
            out.push_str(&blank(skipped.as_str()));
            i += skipped.end();
            continue;
        }
        let c = bytes[i];
        let quote_char = c == b'\'' || c == b'"' || (c == b'`' && language == Language::Js);
        if !quote_char {
            let len = program[i..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&program[i..i + len]);
            i += len;
            continue;
        }
        let prefix = match language {
            Language::Python => PY_PREFIX
                .find(&out)
                .ok()
                .flatten()
                .map(|m| m.as_str().to_owned())
                .unwrap_or_default(),
            Language::Js => String::new(),
        };
        let interpolates = c == b'`' || prefix.to_lowercase().contains('f');
        let single = (c as char).to_string();
        let quote = if language == Language::Python && program[i..].starts_with(&single.repeat(3)) {
            single.repeat(3)
        } else {
            single.clone()
        };
        out.push_str(&quote);
        i += quote.len();
        while i < program.len() && !program[i..].starts_with(&quote) {
            if quote == single && c != b'`' && bytes[i] == b'\n' {
                break;
            }
            if bytes[i] == b'\\' {
                let next = program[i + 1..].chars().next().map_or(0, char::len_utf8);
                let end = (i + 1 + next).min(program.len());
                if keep_strings {
                    out.push_str(&program[i..end]);
                } else {
                    out.push_str(&blank(&program[i..end]));
                }
                i = end;
                continue;
            }
            let opens = interpolates
                && if c == b'`' {
                    program[i..].starts_with("${")
                } else {
                    bytes[i] == b'{' && bytes.get(i + 1) != Some(&b'{')
                };
            if opens {
                let start = i;
                let mut depth = 0;
                while i < program.len() {
                    if bytes[i] == b'{' {
                        depth += 1;
                    } else if bytes[i] == b'}' {
                        depth -= 1;
                        if depth == 0 {
                            i += 1;
                            break;
                        }
                    }
                    i += program[i..].chars().next().map_or(1, char::len_utf8);
                }
                out.push_str(&program[start..i]);
                continue;
            }
            let len = program[i..].chars().next().map_or(1, char::len_utf8);
            if keep_strings || bytes[i] == b'\n' {
                out.push_str(&program[i..i + len]);
            } else {
                out.push_str(&blank(&program[i..i + len]));
            }
            i += len;
        }
        if program[i..].starts_with(&quote) {
            out.push_str(&quote);
            i += quote.len();
        }
    }
    out
}

fn is_close(byte: u8) -> bool {
    matches!(byte, b')' | b']' | b'}')
}

fn is_open(byte: u8) -> bool {
    matches!(byte, b'(' | b'[' | b'{')
}

fn opening_bracket(code: &str, close: usize) -> usize {
    let bytes = code.as_bytes();
    let mut depth = 0;
    let mut i = close as i64;
    while i >= 0 {
        let byte = bytes[i as usize];
        if is_close(byte) {
            depth += 1;
        } else if is_open(byte) {
            depth -= 1;
            if depth == 0 {
                return i as usize;
            }
        }
        i -= 1;
    }
    0
}

pub fn closing_bracket(code: &str, open: usize) -> usize {
    let bytes = code.as_bytes();
    let mut depth = 0;
    for (i, byte) in bytes.iter().enumerate().skip(open) {
        if is_open(*byte) {
            depth += 1;
        } else if is_close(*byte) {
            depth -= 1;
            if depth == 0 {
                return i;
            }
        }
    }
    code.len().saturating_sub(1)
}

fn expression_start(code: &str, name: usize) -> usize {
    let mut start = name;
    loop {
        let Ok(Some(dot)) = DOT_BEFORE.find(&code[..start]) else {
            return start;
        };
        let mut i = start - dot.as_str().len();
        while i > 0 && matches!(code.as_bytes()[i - 1], b')' | b']') {
            i = opening_bracket(code, i - 1);
        }
        let ident = NAME_BEFORE
            .find(&code[..i])
            .ok()
            .flatten()
            .map_or(0, |m| m.as_str().len());
        i -= ident;
        if i == start - dot.as_str().len() {
            return start;
        }
        start = i;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Statement {
    pub raw: String,
    pub code: String,
}

struct Splitter<'p> {
    program: &'p str,
    masked: &'p str,
    language: Language,
    statements: Vec<Statement>,
    start: usize,
}

impl Splitter<'_> {
    fn cut(&mut self, end: usize) {
        let end = end.min(self.masked.len());
        let from_start = self.start.min(end);
        let code = &self.masked[from_start..end];
        let header = match self.language {
            Language::Python => WITH_AS.find(code).ok().flatten().map(|m| m.end()),
            Language::Js => None,
        };
        let parts = match header {
            Some(at) => vec![at, code.len()],
            None => vec![code.len()],
        };
        let mut from = 0;
        for to in parts {
            if !code[from..to].trim().is_empty() {
                self.statements.push(Statement {
                    raw: self.program[from_start + from..from_start + to].to_owned(),
                    code: code[from..to].to_owned(),
                });
            }
            from = to;
        }
        self.start = end + 1;
    }
}

pub fn program_statements(program: &str, language: Language) -> Vec<Statement> {
    let masked = mask_program(program, language, false);
    let bytes = masked.as_bytes();
    let mut splitter = Splitter {
        program,
        masked: &masked,
        language,
        statements: Vec::new(),
        start: 0,
    };
    let mut blocks: Vec<usize> = Vec::new();
    let mut open: Vec<bool> = Vec::new();
    let mut depth = 0usize;
    for (i, &c) in bytes.iter().enumerate() {
        if is_open(c) {
            let since = &masked[splitter.start.min(i)..i];
            let block = c == b'{' && language == Language::Js && test(&BLOCK_START, since);
            open.push(block);
            if block {
                blocks.push(depth);
                depth = 0;
                splitter.cut(i);
            } else {
                depth += 1;
            }
        } else if is_close(c) {
            if open.pop() == Some(true) {
                splitter.cut(i);
                depth = blocks.pop().unwrap_or(0);
            } else {
                depth = depth.saturating_sub(1);
            }
        } else if depth == 0
            && (c == b';'
                || (c == b'\n'
                    && !test(&CONTINUES, &masked[i + 1..])
                    && !(language == Language::Python && i > 0 && bytes[i - 1] == b'\\')))
        {
            splitter.cut(i);
        }
    }
    splitter.cut(masked.len());
    splitter.statements
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Flow {
    Value,
    Maybe,
    Hidden,
    Redacted,
    Exec,
    Http,
    Ui,
    Print,
    Stderr,
    Write,
    Env,
    Unknown,
    Into(String),
}

fn top_level_comma(text: &str) -> bool {
    let mut depth = 0i64;
    for byte in text.bytes() {
        if is_open(byte) {
            depth += 1;
        } else if is_close(byte) {
            depth -= 1;
        } else if byte == b',' && depth == 0 {
            return true;
        }
    }
    false
}

fn call_kind(name: &str) -> Option<Flow> {
    if test(&PRINT_CALL, name) {
        return Some(if test(&STDOUT_CALL, name) {
            Flow::Print
        } else {
            Flow::Stderr
        });
    }
    [
        (&*EXEC_CALL, Flow::Exec),
        (&*HTTP_CALL, Flow::Http),
        (&*UI_CALL, Flow::Ui),
        (&*ENV_CALL, Flow::Env),
        (&*WRITE_CALL, Flow::Write),
    ]
    .into_iter()
    .find(|(regex, _)| test(regex, name))
    .map(|(_, flow)| flow)
}

fn suffix_state(code: &str, end: usize, initial: Flow) -> Option<Flow> {
    let bytes = code.as_bytes();
    let mut state = initial;
    let mut next = end;
    while let Ok(Some(method)) = METHOD.captures(&code[next..]) {
        let name = method.get(1).map_or("", |m| m.as_str());
        let called = format!("x.{name}");
        let is_call = method.get(2).is_some();
        if test(&HIDES, &called) || (!is_call && name == "length") {
            return None;
        }
        if !is_call || !test(&PASS_THROUGH, &called) {
            state = Flow::Maybe;
        }
        next += method.get(0).map_or(0, |m| m.end());
        if !is_call {
            continue;
        }
        let mut depth = 1;
        while next < code.len() && depth > 0 {
            if bytes[next] == b'(' {
                depth += 1;
            } else if bytes[next] == b')' {
                depth -= 1;
            }
            next += 1;
        }
    }
    if test(&INDEXED, &code[next..]) {
        state = Flow::Maybe;
    }
    Some(state)
}

pub fn value_flow(code: &str, start: usize, end: usize, from: usize, initial: Flow) -> Flow {
    if test(&TEST_BEFORE, &code[from.min(start)..start]) || test(&TEST_AFTER, &code[end..]) {
        return Flow::Hidden;
    }
    let Some(mut state) = suffix_state(code, end, initial) else {
        return Flow::Hidden;
    };
    let bytes = code.as_bytes();
    let mut depth = 0;
    let mut i = start as i64 - 1;
    while i >= from as i64 {
        let at = i as usize;
        let c = bytes[at];
        i -= 1;
        if is_close(c) {
            depth += 1;
        }
        if !is_open(c) {
            continue;
        }
        if depth > 0 {
            depth -= 1;
            continue;
        }
        if c == b'[' && test(&INDEXER, &code[from..at]) {
            state = Flow::Maybe;
        }
        if c != b'(' {
            continue;
        }
        let Ok(Some(callee)) = CALLEE.captures(&code[from..at]) else {
            continue;
        };
        let dotted = callee.get(1).is_some();
        let raw_name: String = callee
            .get(2)
            .map_or("", |m| m.as_str())
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        let name = if dotted {
            format!("x.{raw_name}")
        } else {
            raw_name
        };
        if test(&CONDITION, &name) {
            return Flow::Hidden;
        }
        if test(&KEYWORD_CALL, &name) {
            continue;
        }
        let first_argument = !top_level_comma(&code[at + 1..start]);
        if test(&REDACTOR, &name) && first_argument {
            return Flow::Redacted;
        }
        if test(&HIDES, &name) {
            return Flow::Hidden;
        }
        if let Some(kind) = call_kind(&name) {
            return if state == Flow::Maybe && kind != Flow::Env {
                Flow::Unknown
            } else {
                kind
            };
        }
        let into = if dotted {
            None
        } else {
            MUTATOR
                .captures(&name)
                .ok()
                .flatten()
                .and_then(|caps| caps.get(1).map(|m| m.as_str().to_owned()))
        };
        if let Some(into) = into
            && !test(&CONTAINER, &into)
        {
            return if state == Flow::Value {
                Flow::Into(into)
            } else {
                Flow::Unknown
            };
        }
        if !test(&PASS_THROUGH, &name) {
            state = Flow::Maybe;
        }
    }
    state
}

fn replace_reads(statement: &Statement, names: &dyn Fn(&str, &str) -> bool) -> Statement {
    let mut raw = statement.raw.clone();
    let mut code = statement.code.clone();
    loop {
        let mut replaced = false;
        for found in READ_NAMES.captures_iter(&code).filter_map(Result::ok) {
            let (Some(whole), Some(read)) = (found.get(0), found.get(1)) else {
                continue;
            };
            let name_at = read.start();
            let paren = code[name_at..].find('(').map_or(name_at, |at| name_at + at);
            let close = closing_bracket(&code, paren);
            let start = expression_start(&code, name_at);
            let _ = whole;
            let args_end = close.max(paren + 1).min(raw.len());
            let args = (&raw[paren + 1..args_end], &code[paren + 1..args_end]);
            let receiver = (&raw[start..name_at], &code[start..name_at]);
            if !names(args.0, args.1) && !(name_at > start && names(receiver.0, receiver.1)) {
                continue;
            }
            let after = (close + 1).min(raw.len());
            raw = format!("{}{SECRET}{}", &raw[..start], &raw[after..]);
            code = format!("{}{SECRET}{}", &code[..start], &code[after..]);
            replaced = true;
            break;
        }
        if !replaced {
            break;
        }
    }
    Statement { raw, code }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TargetKind {
    Plain,
    Member,
    Env,
    None,
}

struct Target {
    names: Vec<String>,
    kind: TargetKind,
    from: usize,
    to: Option<usize>,
    compound: bool,
}

fn assignment(code: &str, language: Language) -> Target {
    let at = match language {
        Language::Python => PY_HEADER.find(code).ok().flatten().map_or(0, |m| m.end()),
        Language::Js => 0,
    };
    let body = &code[at..];
    let loop_match = match language {
        Language::Python => PY_LOOP.captures(body).ok().flatten(),
        Language::Js => JS_LOOP.captures(body).ok().flatten(),
    };
    if let Some(caps) = loop_match {
        return Target {
            names: caps
                .get(1)
                .map_or("", |m| m.as_str())
                .split(',')
                .map(|name| name.trim().to_owned())
                .collect(),
            kind: TargetKind::Plain,
            from: at + caps.get(0).map_or(0, |m| m.end()),
            to: None,
            compound: false,
        };
    }
    if language == Language::Python
        && let Ok(Some(within)) = PY_WITH.find(body)
        && let Ok(Some(alias)) = PY_AS.captures(body)
        && let (Some(whole), Some(name)) = (alias.get(0), alias.get(1))
    {
        return Target {
            names: vec![name.as_str().to_owned()],
            kind: TargetKind::Plain,
            from: at + within.end(),
            to: Some(at + whole.start()),
            compound: false,
        };
    }
    if let Ok(Some(declared)) = DECLARED.captures(body)
        && let (Some(whole), Some(name)) = (declared.get(0), declared.get(1))
    {
        return Target {
            names: vec![name.as_str().to_owned()],
            kind: TargetKind::Plain,
            from: at + whole.end(),
            to: None,
            compound: false,
        };
    }
    let Ok(Some(target)) = TARGET.captures(body) else {
        return Target {
            names: Vec::new(),
            kind: TargetKind::None,
            from: at,
            to: None,
            compound: false,
        };
    };
    let first = target.get(1).map_or("", |m| m.as_str());
    if test(&PY_KEYWORDS, first) {
        return Target {
            names: Vec::new(),
            kind: TargetKind::None,
            from: at,
            to: None,
            compound: false,
        };
    }
    let member = target.get(2).map_or("", |m| m.as_str());
    let whole = target.get(0).map_or("", |m| m.as_str());
    let kind = if test(&ENV_TARGET, &format!("{first}{member}")) {
        TargetKind::Env
    } else if !member.is_empty() {
        TargetKind::Member
    } else {
        TargetKind::Plain
    };
    Target {
        names: first
            .split(',')
            .map(|name| name.trim().to_owned())
            .collect(),
        kind,
        from: at + whole.len(),
        to: None,
        compound: test(&COMPOUND, whole),
    }
}

fn callback_reads(program: &str) -> String {
    let mut program = program.to_owned();
    let mut from = 0;
    loop {
        let code = mask_program(&program, Language::Js, false);
        let Ok(Some(found)) = READ_FILE_CALL.find_from_pos(&code, from.min(code.len())) else {
            return program;
        };
        let open = found.end() - 1;
        let close = closing_bracket(&code, open);
        let args = &code[open + 1..close.max(open + 1)];
        let callback = CALLBACK.captures(args).ok().flatten();
        from = close;
        let Some(callback) = callback else {
            if close <= open {
                return program;
            }
            continue;
        };
        let (Some(whole), Some(name)) = (callback.get(0), callback.get(1).or(callback.get(2)))
        else {
            continue;
        };
        let body_start = open + 1 + whole.end();
        let braced = code.as_bytes().get(body_start) == Some(&b'{');
        let body_end = if braced {
            closing_bracket(&code, body_start)
        } else {
            close
        };
        let body = program[if braced { body_start + 1 } else { body_start }..body_end].to_owned();
        let start = expression_start(&code, found.start());
        let callee = READ_FILE_TAIL
            .replace(&program[start..open], "readFileSync")
            .into_owned();
        let read = format!(
            "const {} = {callee}({});",
            name.as_str(),
            &program[open + 1..open + 1 + whole.start()]
        );
        let tail = program[(close + 1).min(program.len())..].to_owned();
        program = format!("{}{read}\n{body}\n{tail}", &program[..start]);
        from = start + read.len();
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineUse {
    pub verdict: String,
    pub at: Option<String>,
}

fn verdict(text: &str) -> InlineUse {
    InlineUse {
        verdict: text.to_owned(),
        at: None,
    }
}

struct Defined {
    statement: Statement,
    names: Vec<String>,
}

fn definitions(defined: &[Defined], code: &str, before: usize, level: usize) -> Vec<String> {
    if level == 3 {
        return Vec::new();
    }
    let mut used: Vec<String> = Vec::new();
    for found in USED_NAME.find_iter(code).filter_map(Result::ok) {
        let name = found.as_str().to_owned();
        if !used.contains(&name) {
            used.push(name);
        }
    }
    used.iter()
        .flat_map(|name| {
            (0..before)
                .rev()
                .find(|i| defined[*i].names.contains(name))
                .map(|i| {
                    let mut found = vec![defined[i].statement.raw.clone()];
                    found.extend(definitions(
                        defined,
                        &defined[i].statement.code,
                        i,
                        level + 1,
                    ));
                    found
                })
                .unwrap_or_default()
        })
        .collect()
}

fn mentions(vars: &[String], code: &str) -> bool {
    !vars.is_empty()
        && test(
            &re(&format!(
                r"(?<![\w$.])(?:{})(?![\w$])",
                escape_names(vars.iter())
            )),
            code,
        )
}

#[derive(Default)]
struct Tracker {
    values: Vec<String>,
    maybe: Vec<String>,
    paths: Vec<String>,
    defined: Vec<Defined>,
    uses: Vec<InlineUse>,
    redacts: bool,
    exported: bool,
}

impl Tracker {
    fn flows(&self, code: &str, target: &Target) -> Vec<Flow> {
        let from = target.from.min(code.len());
        let tracked = escape_names(self.values.iter().chain(self.maybe.iter()));
        let scan_end = target.to.unwrap_or(code.len()).min(code.len());
        let pattern = re(&format!(r"(?<![\w$.])(?:{tracked})(?![\w$])(?!\s*=(?!=))"));
        pattern
            .find_iter(&code[..scan_end])
            .filter_map(Result::ok)
            .filter(|found| found.start() >= from)
            .map(|found| {
                let initial = if self.values.iter().any(|v| v == found.as_str()) {
                    Flow::Value
                } else {
                    Flow::Maybe
                };
                value_flow(code, found.start(), found.end(), from, initial)
            })
            .collect()
    }

    fn consume(&mut self, text: &str, at: String) {
        self.uses.push(InlineUse {
            verdict: text.to_owned(),
            at: Some(at),
        });
    }

    fn record(&mut self, flows: &[Flow], raw: &str, code: &str, at: &str, page: &str) {
        let has = |flow: &Flow| flows.contains(flow);
        if has(&Flow::Redacted) {
            self.redacts = true;
        }
        if has(&Flow::Print) {
            self.uses.push(verdict("print (program prints the value)"));
        }
        if has(&Flow::Stderr) {
            self.uses
                .push(verdict("print (program prints the value to stderr)"));
        }
        if has(&Flow::Write) {
            self.uses
                .push(verdict("copy (program writes the value to a file)"));
        }
        if has(&Flow::Exec) {
            if test(&ECHO_EXEC, raw) {
                self.uses.push(verdict("print (program echoes the value)"));
            } else {
                self.consume(
                    "consume (program passes the value to a program)",
                    at.to_owned(),
                );
            }
        } else if self.exported && flows.is_empty() && test(&EXEC_STATEMENT, code) {
            self.consume("consume (program's environment)", at.to_owned());
        }
        if has(&Flow::Http) {
            self.consume(
                "consume (program sends the value in a request)",
                at.to_owned(),
            );
        }
        if has(&Flow::Ui) {
            self.consume(
                "consume (program types the value into a page)",
                page.to_owned(),
            );
        }
        if has(&Flow::Env) {
            self.exported = true;
        }
        for flow in flows {
            if let Flow::Into(name) = flow
                && !self.values.contains(name)
            {
                self.values.push(name.clone());
            }
        }
    }

    fn rebind(
        &mut self,
        target: &Target,
        flows: &[Flow],
        statement: (&str, &str),
        names: &dyn Fn(&str, &str) -> bool,
    ) {
        let (raw, code) = statement;
        let from = target.from.min(code.len());
        let holds_values = flows.contains(&Flow::Value);
        let holds_maybe = !holds_values && flows.contains(&Flow::Maybe);
        match target.kind {
            TargetKind::Env if holds_values => self.exported = true,
            TargetKind::Member if holds_values || holds_maybe => {
                let holder = if holds_values {
                    &mut self.values
                } else {
                    &mut self.maybe
                };
                if let Some(name) = target.names.first()
                    && !holder.contains(name)
                {
                    holder.push(name.clone());
                }
            }
            TargetKind::Plain => {
                for name in &target.names {
                    let kept = target.compound && self.values.contains(name);
                    self.values.retain(|v| v != name);
                    self.maybe.retain(|v| v != name);
                    self.paths.retain(|v| v != name);
                    let rest = (&raw[from.min(raw.len())..], &code[from..]);
                    if holds_maybe {
                        self.maybe.push(name.clone());
                    } else if holds_values || kept {
                        self.values.push(name.clone());
                    } else if flows.is_empty()
                        && (names(rest.0, rest.1) || mentions(&self.paths, rest.1))
                    {
                        self.paths.push(name.clone());
                    }
                }
            }
            TargetKind::Env | TargetKind::Member | TargetKind::None => {}
        }
        if flows.contains(&Flow::Unknown)
            || (target.kind == TargetKind::None && (holds_values || holds_maybe))
        {
            self.uses
                .push(verdict("unknown (inline program uses the value)"));
        }
    }

    fn at(&self, statement: &Statement, code: &str, index: usize, language: Language) -> String {
        let mut lines = vec![statement.raw.clone()];
        for definition in definitions(&self.defined, code, index, 0) {
            if !lines[1..].contains(&definition) {
                lines.push(definition);
            }
        }
        mask_program(&lines.join("\n"), language, true)
    }
}

pub fn inline_program_uses(
    program: &str,
    language: Language,
    names: &dyn Fn(&str, &str) -> bool,
) -> Vec<InlineUse> {
    let mut tracker = Tracker {
        values: vec![SECRET.to_owned()],
        ..Tracker::default()
    };
    let source = match language {
        Language::Js => callback_reads(program),
        Language::Python => program.to_owned(),
    };
    let page = mask_program(program, language, true);
    for (index, statement) in program_statements(&source, language)
        .into_iter()
        .enumerate()
    {
        let paths = tracker.paths.clone();
        let names_file = |raw: &str, code: &str| names(raw, code) || mentions(&paths, code);
        let Statement { raw, code } = replace_reads(&statement, &names_file);
        let target = assignment(&code, language);
        tracker.defined.push(Defined {
            statement: statement.clone(),
            names: target.names.clone(),
        });
        let flows = tracker.flows(&code, &target);
        let at = tracker.at(&statement, &code, index, language);
        tracker.record(&flows, &raw, &code, &at, &page);
        tracker.rebind(&target, &flows, (&raw, &code), names);
    }
    if !tracker.uses.is_empty() {
        return tracker.uses;
    }
    vec![verdict(if tracker.redacts {
        "unknown (inline program redacts the value)"
    } else {
        "unknown (inline program)"
    })]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(raw: &str, _: &str) -> bool {
        raw.contains("/secrets/files/")
    }

    fn verdicts(program: &str, language: Language) -> Vec<String> {
        inline_program_uses(program, language, &names)
            .into_iter()
            .map(|found| found.verdict)
            .collect()
    }

    #[test]
    fn masking_keeps_offsets_and_interpolations() {
        let masked = mask_program("x = f'a{b}c' # é\ny = 'é'", Language::Python, false);
        assert_eq!(masked.len(), "x = f'a{b}c' # é\ny = 'é'".len());
        assert!(masked.contains("{b}"));
        assert!(!masked.contains('#'));
    }

    #[test]
    fn statements_split_at_newlines_semicolons_and_blocks() {
        let statements = program_statements(
            "(async () => { const a = 1; await run(a) })()",
            Language::Js,
        );
        let codes: Vec<&str> = statements.iter().map(|s| s.code.trim()).collect();
        assert!(codes.contains(&"const a = 1"));
        assert!(codes.contains(&"await run(a)"));
    }

    #[test]
    fn python_programs_consume_print_or_hide_the_value() {
        let path = "'/home/user/.s1code/secrets/files/0123456789abcdef0123456789abcdef'";
        let consume = format!(
            "import subprocess\nkey = open({path}).read().strip()\nsubprocess.run(['adb', 'pair', host, key])"
        );
        assert_eq!(
            verdicts(&consume, Language::Python),
            ["consume (program passes the value to a program)"]
        );
        let print = format!("key = open({path}).read()\nprint(key)");
        assert_eq!(
            verdicts(&print, Language::Python),
            ["print (program prints the value)"]
        );
        let hidden = format!("key = open({path}).read()\nprint(len(key))");
        assert_eq!(
            verdicts(&hidden, Language::Python),
            ["unknown (inline program)"]
        );
        let redacted = format!("key = open({path}).read()\nprint(out.replace(key, '[REDACTED]'))");
        assert_eq!(
            verdicts(&redacted, Language::Python),
            ["unknown (inline program redacts the value)"]
        );
    }

    #[test]
    fn javascript_requests_and_written_files() {
        let path = "'/home/user/.s1code/secrets/files/0123456789abcdef0123456789abcdef'";
        let request = format!(
            "const fs = require('fs');\nconst key = fs.readFileSync({path}, 'utf8').trim();\nawait fetch('https://openrouter.ai/api/v1/models', {{ headers: {{ Authorization: `Bearer ${{key}}` }} }});"
        );
        assert_eq!(
            verdicts(&request, Language::Js),
            ["consume (program sends the value in a request)"]
        );
        let copy =
            format!("const key = fs.readFileSync({path});\nfs.writeFileSync('/tmp/k', key);");
        assert_eq!(
            verdicts(&copy, Language::Js),
            ["copy (program writes the value to a file)"]
        );
    }

    #[test]
    fn other_programs_print_through_names_outside_strings() {
        let printed = program_use("$k = `cat /x/secrets/files/a`; print $k", |s| {
            s.contains("secrets/files")
        });
        assert!(printed.prints);
        let literal = program_use("k = File.read('/x/secrets/files/a'); puts 'k done'", |s| {
            s.contains("secrets/files")
        });
        assert!(!literal.prints);
    }
}
