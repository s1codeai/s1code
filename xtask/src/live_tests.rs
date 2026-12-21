use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use oxc_allocator::Allocator;
use oxc_ast::ast::{
    Argument, CallExpression, Expression, ImportDeclarationSpecifier, ObjectPropertyKind, Statement,
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType};

use crate::source::{LineIndex, files, relative};

pub const LIVE_TESTS: &[&str] = &[
    "app/App.test.tsx",
    "app/AddProject.test.tsx",
    "app/Browser.test.tsx",
    "app/Chrome.test.tsx",
    "app/Conversation.test.tsx",
    "app/DesktopLifecycle.test.tsx",
    "app/Feedback.test.tsx",
    "app/HostPressure.test.tsx",
    "app/Menu.test.tsx",
    "app/LinkedItems.test.tsx",
    "app/Motion.test.tsx",
    "app/Picker.test.tsx",
    "app/Render.test.tsx",
    "app/Scenes.test.tsx",
    "app/Settings.test.tsx",
    "app/Updates.test.tsx",
    "app/Workbench.test.tsx",
    "app/visual/updates.test.tsx",
    "app/visual/commit-writing.test.tsx",
    "app/visual/composer.test.tsx",
    "app/visual/conversation.test.tsx",
    "app/visual/live-trace.test.tsx",
    "app/visual/git-actions.test.tsx",
    "app/visual/forge-lists.test.tsx",
    "app/visual/git-auto-pull.test.tsx",
    "app/visual/git-branch-naming.test.tsx",
    "app/visual/git-submodules.test.tsx",
    "app/visual/git-sparse.test.tsx",
    "app/visual/github-app-sign-in.test.tsx",
    "app/visual/git-fetch.test.tsx",
    "app/visual/git-history.test.tsx",
    "app/visual/git-init.test.tsx",
    "app/visual/git-pull.test.tsx",
    "app/visual/git-push.test.tsx",
    "app/visual/git-push-destination.test.tsx",
    "app/visual/git-diverged.test.tsx",
    "app/visual/git-push-unknown-default.test.tsx",
    "app/visual/git-merge.test.tsx",
    "app/visual/issue-links.test.tsx",
    "app/visual/picker.test.tsx",
    "app/visual/polish.test.tsx",
    "app/visual/settings-audit.test.tsx",
    "app/visual/sidebar-marks.test.tsx",
    "app/visual/sidebar-repositories.test.tsx",
    "app/visual/project-clone.test.tsx",
    "app/visual/project-repository.test.tsx",
    "app/visual/settings.test.tsx",
    "app/visual/usage.test.tsx",
    "app/visual/settings-scope.test.tsx",
    "app/visual/connect.test.tsx",
    "app/visual/crash-recovery.test.tsx",
    "app/visual/walk.test.tsx",
    "app/visual/workbench.test.tsx",
    "app/visual/pr-links.test.tsx",
    "app/visual/pr-panel.test.tsx",
    "app/visual/pr-row.test.tsx",
    "app/visual/pr-stack.test.tsx",
    "app/visual/pr-thread.test.tsx",
    "app/visual/git-pr.test.tsx",
    "app/visual/git-states.test.tsx",
    "app/visual/branch-picker.test.tsx",
    "app/visual/worktree-location.test.tsx",
    "app/visual/worktree-management.test.tsx",
    "app/visual/worktree-move.test.tsx",
    "app/visual/worktree-recovery.test.tsx",
    "app/visual/worktree-setup.test.tsx",
    "app/visual/worktree-removal-retry.test.tsx",
    "app/visual/worktree-send.test.tsx",
    "app/visual/worktree-toolbar.test.tsx",
];
pub const WEB_FIXTURES: &[&str] = &[
    "app/visual/updates-web.test.tsx",
    "app/ext/s1-native/tests/local-environment.test.tsx",
];

#[derive(Debug)]
pub struct Open {
    pub line: usize,
    pub col: usize,
    pub motion: bool,
    pub platform: bool,
}

fn names(call: &CallExpression<'_>, option: &str) -> bool {
    let Some(Argument::ObjectExpression(options)) = call.arguments.get(1) else {
        return false;
    };
    options.properties.iter().any(|property| match property {
        ObjectPropertyKind::ObjectProperty(property) => property
            .key
            .static_name()
            .is_some_and(|name| name == option),
        ObjectPropertyKind::SpreadProperty(_) => false,
    })
}

pub fn opens(source: &str, kind: SourceType) -> Result<Vec<Open>, String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, kind).parse();
    if parsed.fatal_error || parsed.diagnostics.has_errors() {
        let message = parsed.diagnostics.errors().next().map_or_else(
            || "unrecoverable syntax error".to_owned(),
            |error| error.message.to_string(),
        );
        return Err(message);
    }
    let mut names = vec!["open"];
    for statement in &parsed.program.body {
        if let Statement::ImportDeclaration(import) = statement
            && import.source.value == "nsh/test"
        {
            for specifier in import.specifiers.iter().flatten() {
                match specifier {
                    ImportDeclarationSpecifier::ImportSpecifier(binding)
                        if binding.imported.name() == "open" =>
                    {
                        names.push(binding.local.name.as_str())
                    }
                    ImportDeclarationSpecifier::ImportNamespaceSpecifier(_) => {
                        return Err(
                            "use a named open import from nsh/test so its runner can be checked"
                                .into(),
                        );
                    }
                    _ => {}
                }
            }
        }
    }
    let mut finder = Finder {
        names,
        index: LineIndex::new(source),
        found: Vec::new(),
    };
    finder.visit_program(&parsed.program);
    Ok(finder.found)
}

struct Finder<'s> {
    names: Vec<&'s str>,
    index: LineIndex<'s>,
    found: Vec<Open>,
}

impl<'a> Visit<'a> for Finder<'_> {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if matches!(&call.callee, Expression::Identifier(identifier) if self.names.contains(&identifier.name.as_str()))
        {
            let (line, col) = self.index.position(call.span().start as usize);
            self.found.push(Open {
                line,
                col,
                motion: names(call, "reducedMotion"),
                platform: names(call, "platform"),
            });
        }
        walk::walk_call_expression(self, call);
    }
}

pub fn shots_command(shown: &str) -> String {
    format!("scripts/shots.sh {shown}")
}

pub fn check_file(root: &Path, path: &Path) -> Result<Vec<String>> {
    let shown = relative(root, path);
    let source = fs::read_to_string(path).with_context(|| format!("reading {shown}"))?;
    let found = opens(&source, SourceType::from_path(path)?).map_err(anyhow::Error::msg)?;
    let mut problems: Vec<String> = found
        .iter()
        .filter(|open| !open.motion)
        .map(|open| format!("{shown}:{}:{}: pass `reducedMotion` to open() (true, or false in a test that checks motion) so the run does not follow the machine's motion setting", open.line, open.col))
        .collect();
    problems.extend(found.iter().filter(|open| !open.platform).map(|open| format!("{shown}:{}:{}: pass `platform` to open() (\"macos\", or another desktop or \"web\" for what differs there): without it the headless app runs as iOS, which s1code does not ship", open.line, open.col)));
    if !LIVE_TESTS.contains(&shown.as_str()) && !WEB_FIXTURES.contains(&shown.as_str()) {
        problems.extend(found.iter().map(|open| format!("{shown}:{}:{}: register the live app test in LIVE_TESTS to run it with an isolated daemon", open.line, open.col)));
    }
    Ok(problems)
}

pub fn check(root: &Path) -> Result<Vec<String>> {
    let app = root.join("app");
    let mut problems = Vec::new();
    for listed in LIVE_TESTS {
        if !root.join(listed).is_file() {
            problems.push(format!(
                "{listed}: missing registered file. Restore it for {} or remove it from LIVE_TESTS.",
                shots_command(listed)
            ));
        }
    }
    for path in files(&app, &[app.join("ext"), app.join(".nsh")]) {
        let shown = relative(root, &path);
        if shown.ends_with(".test.tsx") || shown.ends_with(".test.ts") {
            problems.extend(check_file(root, &path)?);
        }
    }
    Ok(problems)
}
