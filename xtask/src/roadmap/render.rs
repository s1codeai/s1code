use std::fmt::Write as _;

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use serde_json::{Value, json};

use super::model::{Block, Item, Milestone, Progress, Revision, State, StatusFile};

pub const BEGIN: &str = "<!-- roadmap:begin -->";
pub const END: &str = "<!-- roadmap:end -->";
const TEMPLATE: &str = include_str!("page.html");
const DATA_SLOT: &str = "__ROADMAP_DATA__";

pub fn days_from_civil(date: &str) -> Option<i64> {
    let mut parts = date.split('-').map(|part| part.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if m <= 2 {
            yoe + era * 400 + 1
        } else {
            yoe + era * 400
        },
        m,
        d,
    )
}

fn week_span(revision: &Revision, weeks: [u32; 2]) -> String {
    let Some(start) = days_from_civil(&revision.window_start) else {
        return format!("第 {}–{} 周", weeks[0], weeks[1]);
    };
    let (_, m1, d1) = civil_from_days(start + 7 * i64::from(weeks[0] - 1));
    let (_, m2, d2) = civil_from_days(start + 7 * i64::from(weeks[1]) - 1);
    let range = if weeks[0] == weeks[1] {
        format!("第 {} 周", weeks[0])
    } else {
        format!("第 {}–{} 周", weeks[0], weeks[1])
    };
    format!("{range}（{m1:02}-{d1:02} → {m2:02}-{d2:02}）")
}

fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

fn progress_text(progress: Progress) -> String {
    let mut text = format!(
        "{} · 已完成 {}/{}",
        progress.status().badge(),
        progress.done,
        progress.total
    );
    if progress.doing > 0 {
        let _ = write!(text, "，进行中 {}", progress.doing);
    }
    if progress.blocked > 0 {
        let _ = write!(text, "，受阻 {}", progress.blocked);
    }
    text
}

fn schedule(revision: &Revision, milestone: &Milestone) -> String {
    milestone
        .weeks
        .map_or_else(|| "窗口之后".to_owned(), |weeks| week_span(revision, weeks))
}

fn mermaid(revision: &Revision, out: &mut String) {
    out.push_str("```mermaid\nflowchart LR\n");
    let label = |text: &str| text.replace('"', "#quot;");
    for milestone in &revision.milestones {
        let suffix = if milestone.track == "later" {
            "（窗口之后）"
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "    {}[\"{}：{}{suffix}\"]",
            milestone.id,
            milestone.id,
            label(&milestone.name)
        );
    }
    for gate in &revision.gates {
        let _ = writeln!(
            out,
            "    {}([\"{} 第 {} 周：{}\"])",
            gate.id,
            gate.id,
            gate.week,
            label(&gate.name)
        );
    }
    for milestone in &revision.milestones {
        for dep in &milestone.depends {
            let arrow = if milestone.track == "critical" {
                "==>"
            } else {
                "-->"
            };
            let _ = writeln!(out, "    {dep} {arrow} {}", milestone.id);
        }
    }
    for gate in &revision.gates {
        for id in &gate.milestones {
            let _ = writeln!(out, "    {id} -.-> {}", gate.id);
        }
    }
    out.push_str("```\n");
}

pub fn markdown(revisions: &[Revision], status: &StatusFile) -> String {
    let latest = &revisions[revisions.len() - 1];
    let mut out = String::new();
    overview(latest, status, &mut out);
    execution_order(latest, status, &mut out);
    gate_table(latest, status, &mut out);
    upcoming_items(latest, status, &mut out);
    open_block_table(latest, status, &mut out);
    let _ = writeln!(out, "\n### 依赖图\n");
    let _ = writeln!(out, "粗箭头为关键路径上的依赖，虚线指向关卡。\n");
    mermaid(latest, &mut out);

    for milestone in &latest.milestones {
        milestone_section(latest, milestone, status, &mut out);
    }

    revision_log(revisions, &mut out);
    out
}

fn overview(latest: &Revision, status: &StatusFile, out: &mut String) {
    let state = match latest.state {
        State::Adopted => "已采纳",
        State::Draft => "草案，待开发者采纳",
    };
    let all = Progress::of(
        latest
            .items()
            .filter(|(milestone, _)| milestone.track != "later")
            .map(|(_, item)| item),
        status,
    );
    let _ = writeln!(out, "## 里程碑与进度\n");
    let _ = writeln!(
        out,
        "> 本节由 `cargo xtask roadmap` 从 [`docs/roadmap/`](./roadmap/) 生成，请勿手改。当前为 **r{}「{}」**（{}，{}）。可视化页面：[roadmap/index.html](./roadmap/index.html)。\n",
        latest.revision, latest.title, state, latest.date
    );
    let _ = writeln!(out, "**窗口内总进度**：{}。\n", progress_text(all));
}

fn execution_order(latest: &Revision, status: &StatusFile, out: &mut String) {
    let _ = writeln!(out, "### 执行顺序\n");
    let _ = writeln!(out, "| 里程碑 | 轨道 | 周次 | 依赖 | 进度 |");
    let _ = writeln!(out, "| :--- | :--- | :--- | :--- | :--- |");
    for milestone in &latest.milestones {
        let depends = if milestone.depends.is_empty() {
            "—".to_owned()
        } else {
            milestone.depends.join("、")
        };
        let _ = writeln!(
            out,
            "| [{}：{}](#{}) | {} | {} | {} | {} |",
            milestone.id,
            cell(&milestone.name),
            anchor(milestone),
            latest.track_name(&milestone.track),
            schedule(latest, milestone),
            depends,
            progress_text(Progress::of(&milestone.items, status))
        );
    }
}

fn gate_table(latest: &Revision, status: &StatusFile, out: &mut String) {
    if latest.gates.is_empty() {
        return;
    }
    let _ = writeln!(out, "\n### 自举关卡\n");
    let _ = writeln!(out, "| 关卡 | 周末 | 标准 | 依赖里程碑 | 进度 |");
    let _ = writeln!(out, "| :--- | :--- | :--- | :--- | :--- |");
    for gate in &latest.gates {
        let items = latest
            .milestones
            .iter()
            .filter(|m| gate.milestones.contains(&m.id))
            .flat_map(|m| m.items.iter());
        let _ = writeln!(
            out,
            "| {} {} | 第 {} 周 | {} | {} | {} |",
            gate.id,
            cell(&gate.name),
            gate.week,
            cell(&gate.criteria),
            gate.milestones.join("、"),
            progress_text(Progress::of(items, status))
        );
    }
}

fn upcoming_items(latest: &Revision, status: &StatusFile, out: &mut String) {
    let upcoming: Vec<_> = latest
        .next
        .iter()
        .filter_map(|id| latest.item(id))
        .filter(|(_, item)| {
            !matches!(
                status.of(&item.id),
                super::model::Status::Done | super::model::Status::Dropped
            )
        })
        .take(10)
        .collect();
    let block_of = |id: &str| {
        latest
            .blocks
            .iter()
            .find(|block| block.items.iter().any(|item| item == id))
            .map_or_else(|| "—".to_owned(), |block| format!("`{}`", block.id))
    };
    if !upcoming.is_empty() {
        let _ = writeln!(out, "\n### 接下来要做\n");
        let _ = writeln!(out, "按 `next` 顺序列出前 10 个未完成的 PR 级任务。\n");
        let _ = writeln!(out, "| 状态 | 条目 | 任务 | 块 |");
        let _ = writeln!(out, "| :--- | :--- | :--- | :--- |");
        for (_, item) in upcoming {
            let _ = writeln!(
                out,
                "| {} | `{}` | {} | {} |",
                status.of(&item.id).badge(),
                item.id,
                cell(&item.title),
                block_of(&item.id)
            );
        }
    }
}

fn open_block_table(latest: &Revision, status: &StatusFile, out: &mut String) {
    let open_blocks: Vec<_> = latest
        .blocks
        .iter()
        .filter(|block| {
            block.items.iter().any(|id| {
                !matches!(
                    status.of(id),
                    super::model::Status::Done | super::model::Status::Dropped
                )
            })
        })
        .collect();
    if !open_blocks.is_empty() {
        let _ = writeln!(out, "\n### 并行开发块\n");
        let _ = writeln!(
            out,
            "每块交给一个 worktree 和一个负责的 Agent，块内按条目顺序推进；前置合入后再开工，块之间的少量冲突在合并时解决。已完成的块不再列出。\n"
        );
        let _ = writeln!(out, "| 块 | 进度 | 前置 | 条目 | 范围 |");
        let _ = writeln!(out, "| :--- | :--- | :--- | :--- | :--- |");
        for block in open_blocks {
            block_row(latest, block, status, out);
        }
    }
}

fn block_row(latest: &Revision, block: &Block, status: &StatusFile, out: &mut String) {
    let items: Vec<_> = block
        .items
        .iter()
        .filter_map(|id| latest.item(id).map(|(_, item)| item))
        .collect();
    let listed = block
        .items
        .iter()
        .map(|id| match status.of(id) {
            super::model::Status::Done | super::model::Status::Dropped => {
                format!("~~`{id}`~~")
            }
            _ => format!("`{id}`"),
        })
        .collect::<Vec<_>>()
        .join(" ");
    let after = if block.after.is_empty() {
        "—".to_owned()
    } else {
        block
            .after
            .iter()
            .map(|id| format!("`{id}`"))
            .collect::<Vec<_>>()
            .join("、")
    };
    let _ = writeln!(
        out,
        "| `{}` {} | {} | {} | {} | {} |",
        block.id,
        cell(&block.name),
        progress_text(Progress::of(items, status)),
        after,
        listed,
        cell(block.goal.trim())
    );
}

fn milestone_section(
    latest: &Revision,
    milestone: &Milestone,
    status: &StatusFile,
    out: &mut String,
) {
    let progress = Progress::of(&milestone.items, status);
    let _ = writeln!(out, "\n### {}：{}\n", milestone.id, milestone.name);
    if progress.status() == super::model::Status::Done {
        delivered(latest, milestone, progress, status, out);
        return;
    }
    let depends = if milestone.depends.is_empty() {
        "无".to_owned()
    } else {
        milestone.depends.join("、")
    };
    let _ = writeln!(
        out,
        "**轨道**：{} · **周次**：{} · **依赖**：{} · **进度**：{}\n",
        latest.track_name(&milestone.track),
        schedule(latest, milestone),
        depends,
        progress_text(progress)
    );
    let _ = writeln!(out, "**目标。** {}\n", milestone.goal.trim());
    let _ = writeln!(out, "**用户可见结果。** {}\n", milestone.result.trim());
    item_table(milestone, status, out);
    if !milestone.notes.trim().is_empty() {
        out.push_str(milestone.notes.trim());
        out.push('\n');
    }
}

fn item_table(milestone: &Milestone, status: &StatusFile, out: &mut String) {
    if milestone.items.is_empty() {
        return;
    }
    let _ = writeln!(out, "| 状态 | 条目 | 范围项 | 工作量 | 分层 |");
    let _ = writeln!(out, "| :--- | :--- | :--- | :--- | :--- |");
    for item in &milestone.items {
        let scope = item_scope(item, status);
        let _ = writeln!(
            out,
            "| {} | `{}` | {} | {:?} | {} |",
            status.of(&item.id).badge(),
            item.id,
            scope,
            item.effort,
            item.layers.join("、")
        );
    }
    out.push('\n');
}

fn item_scope(item: &Item, status: &StatusFile) -> String {
    let mut scope = format!("**{}**：{}", cell(&item.title), cell(item.detail.trim()));
    if let Some(done) = &item.done {
        let _ = write!(scope, "<br>完成标准：{}", cell(done));
    }
    if let Some(entry) = status.items.get(&item.id) {
        if let Some(pr) = &entry.pr {
            let _ = write!(scope, "<br>[PR]({pr})");
        }
        if let Some(commit) = &entry.commit {
            let _ = write!(scope, "<br>提交 `{commit}`");
        }
        if let Some(note) = &entry.note {
            let _ = write!(scope, "<br>备注：{}", cell(note));
        }
    }
    scope
}

fn revision_log(revisions: &[Revision], out: &mut String) {
    let _ = writeln!(out, "\n### 修订记录\n");
    let _ = writeln!(
        out,
        "每次调整计划都从上一版分叉出新修订；已采纳的修订带封印，不可再改。\n"
    );
    let (older, recent) = revisions.split_at(revisions.len().saturating_sub(2));
    for revision in recent.iter().rev() {
        let state = match revision.state {
            State::Adopted => "已采纳",
            State::Draft => "草案",
        };
        let origin = revision
            .parent
            .map_or_else(|| "基线".to_owned(), |parent| format!("自 r{parent} 分叉"));
        let _ = writeln!(
            out,
            "#### r{}「{}」（{}，{}，{}）\n",
            revision.revision, revision.title, revision.date, state, origin
        );
        let _ = writeln!(out, "{}\n", revision.summary.trim());
        if !revision.changes.is_empty() {
            let _ = writeln!(out, "| 类型 | 对象 | 原因 |");
            let _ = writeln!(out, "| :--- | :--- | :--- |");
            for change in &revision.changes {
                let _ = writeln!(
                    out,
                    "| {} | `{}` | {} |",
                    change.kind.label(),
                    change.target,
                    cell(&change.why)
                );
            }
            out.push('\n');
        }
    }
    if !older.is_empty() {
        let _ = writeln!(
            out,
            "更早的修订只列标题，逐项调整见 `docs/roadmap/revisions/` 或可视化页面：\n"
        );
        for revision in older.iter().rev() {
            let _ = writeln!(
                out,
                "- r{}「{}」（{}）",
                revision.revision, revision.title, revision.date
            );
        }
    }
}

fn delivered(
    revision: &Revision,
    milestone: &Milestone,
    progress: Progress,
    status: &StatusFile,
    out: &mut String,
) {
    let _ = writeln!(
        out,
        "**轨道**：{} · **周次**：{} · **进度**：{}\n",
        revision.track_name(&milestone.track),
        schedule(revision, milestone),
        progress_text(progress)
    );
    let _ = writeln!(out, "**目标。** {}\n", milestone.goal.trim());
    if milestone.items.is_empty() {
        return;
    }
    let _ = writeln!(
        out,
        "<details><summary>已交付的 {} 项与 PR</summary>\n",
        progress.done
    );
    let _ = writeln!(out, "| 状态 | 条目 | 范围项 | 证据 |");
    let _ = writeln!(out, "| :--- | :--- | :--- | :--- |");
    for item in &milestone.items {
        let entry = status.items.get(&item.id);
        let evidence = entry
            .and_then(|entry| {
                entry
                    .pr
                    .as_ref()
                    .map(|pr| format!("[PR]({pr})"))
                    .or_else(|| entry.commit.as_ref().map(|commit| format!("`{commit}`")))
            })
            .unwrap_or_else(|| "—".to_owned());
        let _ = writeln!(
            out,
            "| {} | `{}` | {} | {} |",
            status.of(&item.id).badge(),
            item.id,
            cell(&item.title),
            evidence
        );
    }
    out.push_str("\n</details>\n");
}

fn anchor(milestone: &Milestone) -> String {
    let heading = format!("{}：{}", milestone.id, milestone.name);
    let mut slug = String::new();
    for c in heading.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() || c == '-' || c == '_' {
            slug.push(c);
        } else if c == ' ' {
            slug.push('-');
        }
    }
    slug
}

pub fn splice(document: &str, block: &str) -> Option<String> {
    let start = document.find(BEGIN)? + BEGIN.len();
    let end = document[start..].find(END)? + start;
    Some(format!(
        "{}\n\n{}\n{}",
        &document[..start],
        block.trim_end(),
        &document[end..]
    ))
}

fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
}

pub fn html(source: &str) -> String {
    let mut out = String::new();
    let mut in_head = false;
    for event in Parser::new_ext(
        source,
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH,
    ) {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => out.push_str("<p>"),
                Tag::Heading { level, .. } => {
                    let _ = write!(out, "<h{}>", (level as usize + 2).min(6));
                }
                Tag::Strong => out.push_str("<strong>"),
                Tag::Emphasis => out.push_str("<em>"),
                Tag::Strikethrough => out.push_str("<s>"),
                Tag::List(Some(_)) => out.push_str("<ol>"),
                Tag::List(None) => out.push_str("<ul>"),
                Tag::Item => out.push_str("<li>"),
                Tag::BlockQuote(_) => out.push_str("<blockquote>"),
                Tag::CodeBlock(kind) => {
                    out.push_str("<pre><code");
                    if let CodeBlockKind::Fenced(lang) = kind
                        && !lang.is_empty()
                    {
                        out.push_str(" data-lang=\"");
                        escape(&lang, &mut out);
                        out.push('"');
                    }
                    out.push('>');
                }
                Tag::Table(_) => out.push_str("<div class=\"table\"><table>"),
                Tag::TableHead => {
                    in_head = true;
                    out.push_str("<thead><tr>");
                }
                Tag::TableRow => out.push_str("<tr>"),
                Tag::TableCell => out.push_str(if in_head { "<th>" } else { "<td>" }),
                Tag::Link { dest_url, .. } => {
                    out.push_str("<a href=\"");
                    escape(&dest_url, &mut out);
                    out.push_str("\">");
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => out.push_str("</p>"),
                TagEnd::Heading(level) => {
                    let _ = write!(out, "</h{}>", (level as usize + 2).min(6));
                }
                TagEnd::Strong => out.push_str("</strong>"),
                TagEnd::Emphasis => out.push_str("</em>"),
                TagEnd::Strikethrough => out.push_str("</s>"),
                TagEnd::List(true) => out.push_str("</ol>"),
                TagEnd::List(false) => out.push_str("</ul>"),
                TagEnd::Item => out.push_str("</li>"),
                TagEnd::BlockQuote(_) => out.push_str("</blockquote>"),
                TagEnd::CodeBlock => out.push_str("</code></pre>"),
                TagEnd::Table => out.push_str("</tbody></table></div>"),
                TagEnd::TableHead => {
                    in_head = false;
                    out.push_str("</tr></thead><tbody>");
                }
                TagEnd::TableRow => out.push_str("</tr>"),
                TagEnd::TableCell => out.push_str(if in_head { "</th>" } else { "</td>" }),
                TagEnd::Link => out.push_str("</a>"),
                _ => {}
            },
            Event::Text(text) => escape(&text, &mut out),
            Event::Code(code) => {
                out.push_str("<code>");
                escape(&code, &mut out);
                out.push_str("</code>");
            }
            Event::Html(raw) | Event::InlineHtml(raw) => {
                if raw.trim() == "<br>" {
                    out.push_str("<br>");
                } else {
                    escape(&raw, &mut out);
                }
            }
            Event::SoftBreak => out.push(' '),
            Event::HardBreak => out.push_str("<br>"),
            Event::Rule => out.push_str("<hr>"),
            _ => {}
        }
    }
    out
}

fn inline(source: &str) -> String {
    let rendered = html(source);
    rendered
        .strip_prefix("<p>")
        .and_then(|rest| rest.strip_suffix("</p>"))
        .filter(|inner| !inner.contains("<p>"))
        .map_or(rendered.clone(), str::to_owned)
}

fn revision_json(revision: &Revision) -> Value {
    json!({
        "revision": revision.revision,
        "title": revision.title,
        "date": revision.date,
        "state": revision.state,
        "parent": revision.parent,
        "summary": inline(&revision.summary),
        "windowStart": revision.window_start,
        "windowWeeks": revision.window_weeks,
        "next": revision.next,
        "changes": revision.changes.iter().map(|change| json!({
            "kind": change.kind,
            "label": change.kind.label(),
            "target": change.target,
            "why": inline(&change.why),
        })).collect::<Vec<_>>(),
        "tracks": revision.tracks,
        "blocks": revision.blocks.iter().map(|block| json!({
            "id": block.id,
            "name": block.name,
            "goal": inline(&block.goal),
            "items": block.items,
            "after": block.after,
        })).collect::<Vec<_>>(),
        "gates": revision.gates.iter().map(|gate| json!({
            "id": gate.id,
            "name": gate.name,
            "week": gate.week,
            "criteria": inline(&gate.criteria),
            "milestones": gate.milestones,
        })).collect::<Vec<_>>(),
        "milestones": revision.milestones.iter().map(|milestone| json!({
            "id": milestone.id,
            "name": milestone.name,
            "track": milestone.track,
            "weeks": milestone.weeks,
            "depends": milestone.depends,
            "goal": inline(&milestone.goal),
            "result": inline(&milestone.result),
            "notes": html(&milestone.notes),
            "items": milestone.items.iter().map(|item| json!({
                "id": item.id,
                "title": item.title,
                "detail": inline(&item.detail),
                "effort": item.effort,
                "layers": item.layers,
                "done": item.done.as_deref().map(inline),
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

pub fn page(revisions: &[Revision], status: &StatusFile) -> String {
    let data = json!({
        "revisions": revisions.iter().map(revision_json).collect::<Vec<_>>(),
        "status": status.items,
    });
    let encoded = serde_json::to_string(&data)
        .unwrap_or_else(|_| "null".into())
        .replace("</", "<\\/")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    TEMPLATE.replace(DATA_SLOT, &encoded)
}
