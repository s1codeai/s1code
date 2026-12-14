use std::collections::BTreeSet;
use std::sync::LazyLock;

use fancy_regex::{Captures, Regex};

use super::program::{
    COPY_CALL, Language, inline_program_uses, mask_program, program_language, program_use,
    script_language,
};
use super::scripts::{Scripts, note_heredoc, runs_scripts};
use super::shell::{
    ASSIGNMENT, HEREDOC, decode_shell, env_program, live_parts, split_pipe, unquote, unquoted_text,
    without_assignments, words, xargs_program,
};
use super::{re, test};

pub const SECRET_DIR_PATTERN: &str = r"/\.s1code/secrets/files";

static PRINTERS: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?:sudo\s+)?(?:cat|head|tail|less|more|strings|xxd|od|hexdump|base64|nl|tac|rev|bat|cut|tr|sed|awk|fold|column|jq)\b",
    )
});
static META: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?:ls|stat|file|test|\[\[?|wc|shred|rm|chmod|chown|sha\d*sum|md5sum|du|realpath|readlink)\b|^grep\s+(?:-\w+\s+)*-\w*[qcl]\w*\b",
    )
});
static COUNTERS: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?:wc|sha\d*sum|md5sum)\b|^grep\s+(?:-\w+\s+)*-\w*[qcl]\w*\b"));
static COPIES: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:cp|mv|install|rsync|scp|dd|ln)\b"));
pub static INTERPRETERS: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?:node|python3?|ruby|perl|deno|bun|tsx|npx\s+tsx)\b"));
static SHELLS: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:bash|sh|zsh)\b"));
static SHELL_C: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?:bash|sh|zsh)\s+((?:-\w+\s+)*)-(\w*)c\w*\s+"));
static ENV_LISTING: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?:env|printenv|export\s+-p)\s*$|^(?:env|printenv)\s*\|"));
static VAR_LISTING: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:set|declare\s+-p)\s*$"));
static CURL_VERBOSE: LazyLock<Regex> =
    LazyLock::new(|| re(r"\bcurl\b[^|]*\s(?:-[a-zA-Z]*v[a-zA-Z]*|--verbose|--trace\S*)(?=\s|$)"));
static SET: LazyLock<Regex> = LazyLock::new(|| re(r"^set\s+(.*)$"));
static XTRACE_ON: LazyLock<Regex> = LazyLock::new(|| re(r"^-\w*x"));
static XTRACE_OFF: LazyLock<Regex> = LazyLock::new(|| re(r"^\+\w*x"));
static XTRACE_O_ON: LazyLock<Regex> = LazyLock::new(|| re(r"(?:^|\s)-\w*o\s+xtrace\b"));
static XTRACE_O_OFF: LazyLock<Regex> = LazyLock::new(|| re(r"(?:^|\s)\+o\s+xtrace\b"));
static WRAPPER: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?:function\s+\w+|\w+\s*\(\s*\))\s*\{|^(alias)\s+\w+=|^(eval)\b"));
static SHELL_FILE: LazyLock<Regex> = LazyLock::new(|| re(r"\.(?:sh|bash|zsh)$"));
static OWN_REDIRECT: LazyLock<Regex> = LazyLock::new(|| re(r"(?:^|\s)(?:1|&)?>>?\s*([^&\s]\S*)"));
static LAST_REDIRECT: LazyLock<Regex> = LazyLock::new(|| re(r"(?:^|\s)(?:1|&)?>>?\s*(&?\S+)"));
static PRINT_ROUTED: LazyLock<Regex> = LazyLock::new(|| re(r"^print(?: \(heredoc\))?$"));
static PRINTED_VERDICT: LazyLock<Regex> =
    LazyLock::new(|| re(r"^print \(program (?:prints|echoes) the value\)$"));
static DECLARATION: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(export|local|readonly|declare(?:\s+-\w+)*)\s+"));
static EXPORTING: LazyLock<Regex> = LazyLock::new(|| re(r"^export|-\w*x"));
static SECRET_DIR_VALUE: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"{SECRET_DIR_PATTERN}/?$")));
static LISTED: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?:printenv|env)\s+(\w+)\s*$|^(?:declare|typeset)\s+-p\s+(\w+)"));
static HARMLESS: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?:echo|printf|true|:|cd|ls|pwd|sleep|wait)\b"));
static POSITIONAL: LazyLock<Regex> = LazyLock::new(|| re(r#""?\$\{?(\d)\}?"?"#));
static XARGS: LazyLock<Regex> = LazyLock::new(|| re(r"^xargs\b"));
static ECHO_PRINTF: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:echo|printf)\b"));
static TEE: LazyLock<Regex> = LazyLock::new(|| re(r"\btee\b"));
static INLINE_FLAG: LazyLock<Regex> = LazyLock::new(|| re(r"\s-(?:e|c|p|-eval|-print)\s"));
static INLINE_PROGRAM: LazyLock<Regex> =
    LazyLock::new(|| re(r#"\s-(?:e|c|p|-eval|-print)\s+("(?:\\.|[^"\\])*"|'[^']*')"#));
static GREP: LazyLock<Regex> = LazyLock::new(|| re(r"^grep\b"));
static SOURCE: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:source|\.)\s"));
static PRINTENV: LazyLock<Regex> = LazyLock::new(|| re(r"^printenv\b"));
static ENV: LazyLock<Regex> = LazyLock::new(|| re(r"^env\b"));
static ENV_LISTS: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:$|env\b|printenv\b)"));
static CAT: LazyLock<Regex> = LazyLock::new(|| re(r"^cat\b"));
static DOUBLE_QUOTED: LazyLock<Regex> = LazyLock::new(|| re(r#""(?:\\.|[^"\\])*""#));
static ASSIGNED_STAGE: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*\w+="));
static FILE_FLAG: LazyLock<Regex> = LazyLock::new(|| {
    re(r#"--?[\w-]*file(?:=|\s+)["']?$|(?:-d|--data(?:-binary|-raw)?|-F)\s+["']?@$"#)
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileUse {
    pub verdict: String,
    pub at: String,
}

fn file_id(path: &str) -> &str {
    &path[path.len().saturating_sub(32)..]
}

fn escape(text: &str) -> String {
    fancy_regex::escape(text).into_owned()
}

#[derive(Clone, Default)]
struct Vars {
    file: BTreeSet<String>,
    dir: BTreeSet<String>,
    secret: BTreeSet<String>,
    exported: BTreeSet<String>,
}

struct Classifier<'f> {
    files: &'f [String],
    ids: String,
    file_ids: Vec<String>,
    joins: Vec<String>,
    uses: Vec<FileUse>,
    known: Scripts,
    reading: BTreeSet<String>,
    vars: Vars,
    xtrace: bool,
}

struct After {
    stages: Vec<String>,
    target: Option<String>,
}

fn alternation(names: &BTreeSet<String>) -> String {
    if names.is_empty() {
        "(?!)".to_owned()
    } else {
        names.iter().cloned().collect::<Vec<_>>().join("|")
    }
}

impl Classifier<'_> {
    fn add(&mut self, verdict: &str, at: &str) {
        self.uses.push(FileUse {
            verdict: verdict.to_owned(),
            at: at.to_owned(),
        });
    }

    fn file_ref(&self) -> String {
        let parts: Vec<String> = self
            .files
            .iter()
            .map(|file| escape(file))
            .chain(self.vars.file.iter().map(|v| format!(r"\$\{{?{v}\b\}}?")))
            .chain(
                self.vars
                    .dir
                    .iter()
                    .map(|v| format!(r"\$\{{?{v}\b\}}?/(?:{})\b", self.ids)),
            )
            .chain(self.joins.iter().cloned())
            .collect();
        if parts.is_empty() {
            "(?!)".to_owned()
        } else {
            parts.join("|")
        }
    }

    fn file_ref_re(&self) -> Regex {
        re(&self.file_ref())
    }

    fn read(&self) -> String {
        format!(r#"(?:cat\s+|<\s*)["']?(?:{})["']?"#, self.file_ref())
    }

    fn uses_secret_var(&self, text: &str) -> bool {
        self.vars
            .secret
            .iter()
            .any(|v| test(&re(&format!(r"\$\{{?{v}\b")), text))
    }

    fn touches(&self, text: &str) -> bool {
        test(&self.file_ref_re(), text) || self.uses_secret_var(text)
    }

    fn unquoted(&self, text: &str) -> String {
        unquoted_text(text, |literal| {
            self.files.iter().any(|file| file == literal)
        })
    }

    fn holds_value(&self, word: &str) -> bool {
        test(&re(&format!(r#"^"?\$\({}\)"?$"#, self.read())), word)
            || test(
                &re(&format!(
                    r#"^"?\$\{{?(?:{})\b\}}?"?$"#,
                    alternation(&self.vars.secret)
                )),
                word,
            )
    }

    fn names_file(&self, word: &str) -> bool {
        self.files.iter().any(|file| *file == unquote(word))
            || test(
                &re(&format!(
                    r#"^"?\$\{{?(?:{})\b\}}?"?$"#,
                    alternation(&self.vars.file)
                )),
                word,
            )
    }

    fn in_child(&mut self, parent_text: &str, run: impl FnOnce(&mut Self)) {
        let saved = self.vars.clone();
        let traced = self.xtrace;
        let exported = self.vars.exported.clone();
        let keep = |name: &String| {
            exported.contains(name) || test(&re(&format!(r"\$\{{?{name}\b")), parent_text)
        };
        self.vars.file.retain(keep);
        self.vars.dir.retain(keep);
        self.vars.secret.retain(keep);
        run(self);
        self.xtrace = traced;
        self.vars = saved;
    }

    fn flows_out(&self, after: &[String], redirect: Option<&str>, at: &str) -> FileUse {
        let found = |verdict: &str, at: &str| FileUse {
            verdict: verdict.to_owned(),
            at: at.to_owned(),
        };
        for stage in after {
            let head = without_assignments(stage);
            if test(&TEE, &head) {
                return found("copy", stage);
            }
            if test(&COUNTERS, &head) {
                return found("meta", stage);
            }
            if test(&XARGS, &head) {
                let program = xargs_program(&head);
                if test(&SHELLS, &program) {
                    return found("unknown (xargs shell)", stage);
                }
                if program.is_empty() || test(&ECHO_PRINTF, &program) || test(&PRINTERS, &program) {
                    return found("print (xargs prints it)", stage);
                }
                return found("consume (piped to a program)", stage);
            }
            if test(&SHELLS, &head) {
                return found("unknown (piped to a shell)", stage);
            }
            if test(&INTERPRETERS, &head) && test(&INLINE_FLAG, &head) {
                return found("unknown (piped to an inline program)", stage);
            }
            if !test(&PRINTERS, &head) && !test(&GREP, &head) {
                return found("consume (piped to a program)", stage);
            }
            if let Some(sent) = first_group(&OWN_REDIRECT, stage) {
                return found(
                    if sent == "/dev/null" {
                        "meta (discarded)"
                    } else {
                        "copy"
                    },
                    stage,
                );
            }
        }
        match redirect {
            Some("/dev/null") => found("meta (discarded)", at),
            Some(_) => found("copy", at),
            None => found("print", at),
        }
    }

    fn flow(&mut self, after: &[String], redirect: Option<&str>, at: &str) {
        let use_ = self.flows_out(after, redirect, at);
        self.uses.push(use_);
    }

    fn printed(&mut self, verdict: &str, at: &str, after: &After) {
        if test(&PRINTED_VERDICT, verdict) && (!after.stages.is_empty() || after.target.is_some()) {
            self.flow(&after.stages, after.target.as_deref(), at);
        } else {
            self.add(verdict, at);
        }
    }

    fn add_program(&mut self, program: &str, head: &str, at: &str, after: &After) {
        let language = program_language(head);
        let code = match language {
            Some(language) => mask_program(program, language, false),
            None => program.to_owned(),
        };
        let file_ref = self.file_ref_re();
        let mut offset = 0;
        for statement in code.split([';', '\n']) {
            let end = (offset + statement.len()).min(program.len());
            let raw = &program[offset.min(end)..end];
            offset += statement.len() + 1;
            if test(&COPY_CALL, statement) && test(&file_ref, raw) {
                self.add("copy (program copies the file)", at);
                return;
            }
        }
        if let Some(language) = language {
            let names = |raw: &str, _: &str| test(&file_ref, raw);
            for found in inline_program_uses(program, language, &names) {
                let where_ = found.at.unwrap_or_else(|| at.to_owned());
                self.printed(&found.verdict, &where_, after);
            }
            return;
        }
        let found = program_use(program, |statement| test(&file_ref, statement));
        if found.prints {
            let verdict = if found.stderr {
                "print (program prints the value to stderr)"
            } else {
                "print (program prints the value)"
            };
            self.printed(verdict, at, after);
        } else {
            self.add(
                if found.redacts {
                    "unknown (inline program redacts the value)"
                } else {
                    "unknown (inline program)"
                },
                at,
            );
        }
    }

    fn script_verdict(&self, path: &str, source: &str, stage: &str) -> FileUse {
        let language = script_language(path, source, stage);
        let program = match language {
            Some(language) => mask_program(source, language, true),
            None => source.to_owned(),
        };
        let found = program_use(&program, |statement| {
            self.file_ids
                .iter()
                .any(|id| statement.contains(id.as_str()))
        });
        let verdict = |text: &str, at: String| FileUse {
            verdict: text.to_owned(),
            at,
        };
        if found.prints {
            return verdict(
                if found.stderr {
                    "print (script prints the value to stderr)"
                } else {
                    "print (script prints the value)"
                },
                stage.to_owned(),
            );
        }
        if found.writes {
            return verdict("copy (script writes the value to a file)", stage.to_owned());
        }
        if let Some(passes) = found.passes {
            return verdict(
                "consume (script passes the value on)",
                format!("{stage}\n{passes}"),
            );
        }
        verdict("unknown (script)", stage.to_owned())
    }

    fn assignments(&mut self, part: &str) -> bool {
        let declaration = DECLARATION.captures(part).ok().flatten();
        let (exporting, rest) = match &declaration {
            Some(caps) => (
                test(&EXPORTING, caps.get(1).map_or("", |m| m.as_str())),
                &part[caps.get(0).map_or(0, |m| m.end())..],
            ),
            None => (false, part),
        };
        let list = words(rest);
        let parsed: Vec<Option<(String, String)>> = list
            .iter()
            .map(|word| {
                ASSIGNMENT.captures(word).ok().flatten().map(|caps| {
                    (
                        caps.get(1).map_or("", |m| m.as_str()).to_owned(),
                        caps.get(2).map_or("", |m| m.as_str()).to_owned(),
                    )
                })
            })
            .collect();
        let unclear = parsed.iter().flatten().any(|(_, value)| {
            self.touches(value) && !self.names_file(value) && !self.holds_value(value)
        });
        if list.is_empty() || unclear || parsed.iter().any(Option::is_none) {
            if exporting && !list.is_empty() && list.iter().all(|w| self.vars.secret.contains(w)) {
                self.vars.exported.extend(list);
                return true;
            }
            return false;
        }
        for (name, value) in parsed.into_iter().flatten() {
            let dir = test(&SECRET_DIR_VALUE, &unquote(&value));
            let file = !dir && self.names_file(&value);
            let holds = !dir && !file && self.holds_value(&value);
            let exported = exporting || self.vars.exported.contains(&name);
            self.vars.dir.remove(&name);
            self.vars.file.remove(&name);
            self.vars.secret.remove(&name);
            self.vars.exported.remove(&name);
            if dir {
                self.vars.dir.insert(name);
            } else if file {
                self.vars.file.insert(name);
            } else if holds {
                self.vars.secret.insert(name.clone());
                if exported {
                    self.vars.exported.insert(name);
                }
                let verdict = if self.xtrace {
                    "print (xtrace echoes the expanded value)"
                } else if exporting {
                    "meta (exported)"
                } else {
                    "meta (assigned to a variable)"
                };
                self.add(verdict, part);
            }
        }
        true
    }

    fn set_flags(&mut self, set: &str) {
        for flag in set.split_whitespace() {
            if test(&XTRACE_ON, flag) {
                self.xtrace = true;
            }
            if test(&XTRACE_OFF, flag) {
                self.xtrace = false;
            }
        }
        if test(&XTRACE_O_ON, set) {
            self.xtrace = true;
        }
        if test(&XTRACE_O_OFF, set) {
            self.xtrace = false;
        }
    }

    fn written_scripts(&mut self, part: &str) {
        let pipeline = split_pipe(part);
        for (index, stage) in pipeline.iter().enumerate() {
            for path in runs_scripts(stage, &self.known) {
                let source = self.known.get(&path).cloned().unwrap_or_default();
                if !self.file_ids.iter().any(|id| source.contains(id.as_str())) {
                    continue;
                }
                let own = first_group(&OWN_REDIRECT, stage);
                let after: Vec<String> = match &own {
                    Some(_) => Vec::new(),
                    None => pipeline[index + 1..].to_vec(),
                };
                let routed = !after.is_empty() || own.is_some();
                if !self.reading.contains(&path)
                    && (test(&SHELL_FILE, &path) || test(&SHELLS, &without_assignments(stage)))
                {
                    let before = self.uses.len();
                    self.reading.insert(path.clone());
                    self.in_child("", |me| me.visit(&source));
                    self.reading.remove(&path);
                    if self.uses.len() > before {
                        if routed {
                            let added: Vec<FileUse> = self.uses.split_off(before);
                            for found in added {
                                if test(&PRINT_ROUTED, &found.verdict) {
                                    self.flow(&after, own.as_deref(), stage);
                                } else {
                                    self.uses.push(found);
                                }
                            }
                        }
                        continue;
                    }
                }
                let found = self.script_verdict(&path, &source, stage);
                if found.verdict == "print (script prints the value)" && routed {
                    self.flow(&after, own.as_deref(), stage);
                } else {
                    self.uses.push(found);
                }
            }
        }
    }

    fn shell_c(&mut self, part: &str, bare: &str, shell: &Captures<'_, str>) {
        let raw = words(&bare[shell.get(0).map_or(0, |m| m.end())..]);
        let decoded: Vec<String> = raw.iter().map(|word| decode_shell(word)).collect();
        let source = decoded.first().cloned().unwrap_or_default();
        let args: Vec<String> = decoded.iter().skip(1).cloned().collect();
        let traced = self.xtrace;
        let flags = format!(
            "{}{}",
            shell.get(1).map_or("", |m| m.as_str()),
            shell.get(2).map_or("", |m| m.as_str())
        );
        if flags.contains('x') {
            self.xtrace = true;
        }
        let mut expanded: Vec<String> = vec![part[..part.len() - bare.len()].to_owned()];
        if !raw.first().is_some_and(|word| word.starts_with('\'')) {
            expanded.push(source.clone());
        }
        expanded.extend(args.iter().cloned());
        let script = POSITIONAL
            .replace_all(&source, |caps: &Captures<'_, str>| {
                let whole = caps.get(0).map_or("", |m| m.as_str()).to_owned();
                caps.get(1)
                    .and_then(|n| n.as_str().parse::<usize>().ok())
                    .and_then(|n| args.get(n))
                    .map_or(whole, |arg| format!("\"{arg}\""))
            })
            .into_owned();
        self.in_child(&expanded.join(" "), |me| me.visit(&script));
        self.xtrace = traced;
    }

    fn heredoc(
        &mut self,
        part: &str,
        stages: &[String],
        to_file: Option<&str>,
        caps: &Captures<'_, str>,
    ) {
        let body = caps.get(4).map_or("", |m| m.as_str());
        let head = without_assignments(stages.first().map_or("", String::as_str));
        let quoted = caps.get(1).is_some_and(|m| !m.as_str().is_empty());
        let read = self.read();
        let expands = test(&re(&format!(r"\$\([^)]*?{read}|`[^`]*?{read}")), body)
            || self.uses_secret_var(body);
        let fed_to_shell = test(&SHELLS, &head)
            || stages[1.min(stages.len())..]
                .iter()
                .any(|stage| test(&SHELLS, &without_assignments(stage)));
        if fed_to_shell && !test(&SHELL_C, &head) {
            let script = if quoted {
                body.to_owned()
            } else {
                decode_shell(&format!("\"{body}\""))
            };
            self.visit(&script);
        } else if test(&INTERPRETERS, &head) {
            let after = After {
                stages: stages[1.min(stages.len())..].to_vec(),
                target: to_file.map(str::to_owned),
            };
            self.add_program(body, &head, part, &after);
        } else if quoted || !expands {
            self.add(
                if to_file.is_some() {
                    "meta (script that reads the file later)"
                } else {
                    "meta (literal text)"
                },
                part,
            );
        } else if self.xtrace {
            self.add("print (xtrace echoes the expanded value)", part);
        } else {
            let found = self.flows_out(&stages[1.min(stages.len())..], to_file, part);
            let verdict = if found.verdict == "print" {
                "print (heredoc)".to_owned()
            } else {
                found.verdict
            };
            self.uses.push(FileUse {
                verdict,
                at: found.at,
            });
        }
    }

    fn stage(&mut self, stages: &[String], at: usize, to_file: Option<&str>) {
        let stage = &stages[at];
        let head = without_assignments(stage);
        let own = if at + 1 < stages.len() {
            first_group(&OWN_REDIRECT, stage)
        } else {
            None
        };
        let downstream: Vec<String> = match &own {
            Some(_) => Vec::new(),
            None => stages[at + 1..].to_vec(),
        };
        let target = own.clone().or(to_file.map(str::to_owned));
        let unquoted = self.unquoted(stage);
        let read = self.read();
        let substitution = test(&re(&format!(r"\$\({read}\)|`{read}`")), &unquoted)
            || (!test(&ASSIGNED_STAGE, stage)
                && test(&re(&format!(r"\$\([^)]*?{read}|`[^`]*?{read}")), &unquoted))
            || self.uses_secret_var(&unquoted);
        let stdin = test(
            &re(&format!(r#"(?:^|\s)0?<\s*["']?(?:{})"#, self.file_ref())),
            stage,
        );
        if test(&COPIES, &head) {
            self.add("copy", stage);
        } else if test(&SOURCE, &head) {
            self.add("print (sourcing runs the value as a command)", stage);
        } else if test(&INTERPRETERS, &head) && !substitution {
            let inline = first_group(&INLINE_PROGRAM, &head);
            if let Some(inline) = inline.filter(|inline| self.touches(inline)) {
                let after = After {
                    stages: downstream,
                    target,
                };
                self.add_program(&decode_shell(&inline), &head, stage, &after);
            } else if stdin {
                self.add("consume (stdin of a program)", stage);
            } else {
                self.add("consume (path to a program)", stage);
            }
        } else if test(&META, &head) && !substitution {
            self.add("meta", stage);
        } else if substitution {
            let env = env_program(&head);
            if self.xtrace {
                self.add("print (xtrace echoes the expanded value)", stage);
            } else if test(&ECHO_PRINTF, &head) {
                self.flow(&downstream, target.as_deref(), stage);
            } else if test(&CURL_VERBOSE, &head) {
                self.add("print (curl -v echoes headers)", stage);
            } else if test(&PRINTENV, &head) || (test(&ENV, &head) && test(&ENV_LISTS, &env)) {
                self.add("print (environment listing)", stage);
            } else if test(&ENV, &head) && test(&SHELLS, &env) {
                self.add("unknown (env runs a shell)", stage);
            } else if test(&CAT, &head) && target.is_some() {
                self.add("copy", stage);
            } else {
                let bare = DOUBLE_QUOTED.replace_all(&unquoted, "\"\"");
                let verdict = if test(&re(&format!(r"\$\({read}\)")), &bare) {
                    "consume (unquoted argument)"
                } else {
                    "consume (argument or env of a program)"
                };
                self.add(verdict, stage);
            }
        } else if stdin && !test(&PRINTERS, &head) {
            self.add("consume (stdin of a program)", stage);
        } else if test(&PRINTERS, &head) || test(&GREP, &head) {
            self.flow(&downstream, target.as_deref(), stage);
        } else {
            let before = self
                .file_ref_re()
                .split(stage)
                .filter_map(Result::ok)
                .next()
                .unwrap_or_default()
                .to_owned();
            if test(&FILE_FLAG, &before) {
                self.add("consume (file flag)", stage);
            } else {
                self.add("unknown", stage);
            }
        }
    }

    fn visit(&mut self, script: &str) {
        for part in live_parts(script) {
            let part = part.text;
            if let Some(set) = first_group(&SET, &part) {
                self.set_flags(&set);
                continue;
            }
            if let Ok(Some(wrapper)) = WRAPPER.captures(&part) {
                if self.touches(&part) {
                    let kind = wrapper
                        .get(1)
                        .or(wrapper.get(2))
                        .map_or("function", |m| m.as_str());
                    self.add(&format!("unknown ({kind})"), &part);
                }
                continue;
            }
            self.written_scripts(&part);
            note_heredoc(&part, &mut self.known, false);
            if self.assignments(&part) {
                continue;
            }
            let read_into = re(&format!(
                r#"^read\s+(?:-\w+\s+)*(\w+)\s*<\s*["']?(?:{})"#,
                self.file_ref()
            ));
            if let Some(name) = first_group(&read_into, &part) {
                self.vars.secret.insert(name);
                self.add("meta (read into a variable)", &part);
                continue;
            }
            let bare = without_assignments(&part);
            if !self.vars.secret.is_empty() {
                let listed = LISTED.captures(&bare).ok().flatten();
                let exported_listed = listed
                    .as_ref()
                    .and_then(|caps| caps.get(1))
                    .is_some_and(|name| self.vars.exported.contains(name.as_str()));
                let declared_listed = listed
                    .as_ref()
                    .and_then(|caps| caps.get(2))
                    .is_some_and(|name| self.vars.secret.contains(name.as_str()));
                if (test(&ENV_LISTING, &bare) && !self.vars.exported.is_empty())
                    || test(&VAR_LISTING, &bare)
                    || exported_listed
                    || declared_listed
                {
                    self.add("print (environment listing)", &part);
                    continue;
                }
            }
            if !self.touches(&part) {
                if !self.vars.exported.is_empty() && !test(&HARMLESS, &bare) {
                    self.add("consume (exported to a later command)", &part);
                }
                continue;
            }
            if let Ok(Some(shell)) = SHELL_C.captures(bare.as_str()) {
                self.shell_c(&part, &bare, &shell);
                continue;
            }
            let heredoc = HEREDOC.captures(part.as_str()).ok().flatten();
            let outside = match &heredoc {
                Some(caps) => {
                    let whole = caps.get(0).map_or(0..0, |m| m.range());
                    format!(
                        "{}{}{}",
                        &part[..whole.start],
                        caps.get(3).map_or("", |m| m.as_str()),
                        &part[whole.end..]
                    )
                }
                None => part.clone(),
            };
            let stages = split_pipe(&outside);
            let redirect = stages
                .last()
                .and_then(|stage| first_group(&LAST_REDIRECT, stage));
            let to_file = redirect.filter(|redirect| !redirect.starts_with('&'));
            if let Some(caps) = &heredoc
                && self.touches(caps.get(4).map_or("", |m| m.as_str()))
                && !self.touches(&self.unquoted(&outside))
            {
                self.heredoc(&part, &stages, to_file.as_deref(), caps);
                continue;
            }
            for at in 0..stages.len() {
                let stage = &stages[at];
                let interpreter = test(&INTERPRETERS, &without_assignments(stage));
                if !self.touches(&self.unquoted(stage)) && !(interpreter && self.touches(stage)) {
                    continue;
                }
                self.stage(&stages, at, to_file.as_deref());
            }
        }
    }
}

fn first_group(regex: &Regex, text: &str) -> Option<String> {
    regex
        .captures(text)
        .ok()
        .flatten()
        .and_then(|caps| caps.get(1).map(|m| m.as_str().to_owned()))
}

fn assignment_count(code: &str, name: &str) -> usize {
    re(&format!(r"(?<![\w.]){name}\s*=(?!=)"))
        .find_iter(code)
        .filter_map(Result::ok)
        .count()
}

pub fn classify_file_use(command: &str, files: &[String], scripts: &Scripts) -> Vec<FileUse> {
    let mut ids: Vec<String> = Vec::new();
    for file in files {
        let id = file_id(file).to_owned();
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    let ids = ids.join("|");
    let mut dirs: Vec<String> = Vec::new();
    for file in files {
        let dir = escape(&file[..file.len().saturating_sub(33)]);
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    let dirs = dirs.join("|");
    let secrets_dir =
        format!(r#"(?:pathlib\.)?Path\(\s*['"](?:{dirs})/?['"]\s*\)|['"](?:{dirs})/?['"]"#);
    let code = mask_program(command, Language::Python, true);
    let dir_assignments: Vec<String> = re(&format!(
        r"(?<![\w.])([A-Za-z_]\w*)\s*=\s*(?:{secrets_dir})(?=[ \t]*(?:[;\n#]|$))"
    ))
    .captures_iter(command)
    .filter_map(Result::ok)
    .filter_map(|caps| {
        let name = caps.get(1)?;
        code[name.start()..]
            .starts_with(name.as_str())
            .then(|| name.as_str().to_owned())
    })
    .collect();
    let mut dir_names: Vec<String> = Vec::new();
    for name in &dir_assignments {
        let count = dir_assignments
            .iter()
            .filter(|other| *other == name)
            .count();
        if !dir_names.contains(name) && assignment_count(&code, name) == count {
            dir_names.push(name.clone());
        }
    }
    let dir_expr = std::iter::once(secrets_dir)
        .chain(
            dir_names
                .iter()
                .map(|name| format!(r"(?<![\w.]){name}(?!\w)")),
        )
        .collect::<Vec<_>>()
        .join("|");
    let joins = if ids.is_empty() {
        Vec::new()
    } else {
        vec![
            format!(r#"(?:{dir_expr})\s*/\s*['"](?:{ids})['"]"#),
            format!(r#"os\.path\.join\(\s*(?:{dir_expr})\s*,\s*['"](?:{ids})['"]\s*(?:,\s*)?\)"#),
        ]
    };
    let mut classifier = Classifier {
        files,
        ids,
        file_ids: files.iter().map(|file| file_id(file).to_owned()).collect(),
        joins,
        uses: Vec::new(),
        known: scripts.clone(),
        reading: BTreeSet::new(),
        vars: Vars::default(),
        xtrace: false,
    };
    classifier.visit(command);
    classifier.uses
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "/home/user/.s1code/secrets/files/0123456789abcdef0123456789abcdef";

    fn verdicts(command: &str) -> Vec<String> {
        classify_file_use(command, &[FILE.to_owned()], &Scripts::new())
            .into_iter()
            .map(|found| found.verdict)
            .collect()
    }

    #[test]
    fn reads_are_classed_by_where_the_value_goes() {
        assert_eq!(verdicts(&format!("cat {FILE}")), ["print"]);
        assert_eq!(verdicts(&format!("cat {FILE} > /tmp/k")), ["copy"]);
        assert_eq!(verdicts(&format!("cat {FILE} | wc -c")), ["meta"]);
        assert_eq!(
            verdicts(&format!("adb pair 1.2.3.4:5 \"$(cat {FILE})\"")),
            ["consume (argument or env of a program)"]
        );
        assert_eq!(
            verdicts(&format!("sudo -S -p '' dnf update < {FILE}")),
            ["consume (stdin of a program)"]
        );
        assert_eq!(verdicts(&format!("ls -l {FILE}")), ["meta"]);
        assert_eq!(verdicts(&format!("cp {FILE} /tmp/x")), ["copy"]);
    }

    #[test]
    fn variables_exports_and_xtrace_are_followed() {
        assert_eq!(
            verdicts(&format!(
                "K=\"$(cat {FILE})\"; curl -H \"Authorization: $K\" https://x"
            )),
            [
                "meta (assigned to a variable)",
                "consume (argument or env of a program)"
            ]
        );
        assert_eq!(
            verdicts(&format!("export K=\"$(cat {FILE})\"; wrangler deploy")),
            ["meta (exported)", "consume (exported to a later command)"]
        );
        assert_eq!(
            verdicts(&format!("set -x; adb pair h \"$(cat {FILE})\"")),
            ["print (xtrace echoes the expanded value)"]
        );
        assert!(verdicts(&format!("echo 'adb pair \"$(cat {FILE})\"'")).is_empty());
    }

    #[test]
    fn inline_programs_are_read_statement_by_statement() {
        let command = format!(
            "python3 -c \"import subprocess; k=open('{FILE}').read(); subprocess.run(['adb','pair','h',k])\""
        );
        assert_eq!(
            verdicts(&command),
            ["consume (program passes the value to a program)"]
        );
    }
}
