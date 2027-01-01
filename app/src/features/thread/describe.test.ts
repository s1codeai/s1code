import { expect, test } from "nsh/test";
import { setLocale, t } from "nsh/i18n";
import agyEdit from "../../../../crates/s1-acp/tests/fixtures/agy-edit.json";
import s1Catalog from "../../../../docs/orchestration-tools.json";
import type { ApprovalView, ChatOutcomeView, ItemView, ThreadView } from "../../store/types";
import { childStatus, describeItem, exploredSummary as summarize, subagentActive, thoughtLine, workedSummary } from "./describe";
import { traceNames } from "./rows";
import { describesS1Tool } from "./s1tools";

function withLocale<T>(locale: string, run: () => T): T {
  setLocale(locale);
  try {
    return run();
  } finally {
    setLocale("en");
  }
}

function read(action: ItemView["action"], target: string, status: ItemView["status"]): ItemView {
  return { kind: "readSearch", action, target, status, preview: "", locations: [] } as unknown as ItemView;
}

function exploredSummary(items: ItemView[], approval?: ApprovalView, tail = false, open = false, root?: string) {
  return summarize(items, item => item, approval, tail, open, root);
}

const generic = (extra: Partial<ItemView>) => ({
  kind: "generic", action: "call", status: "completed", tool: "lookup", target: "", preview: "", images: [], webResults: [], input: [], parts: [], ...extra,
} as unknown as ItemView);

test("a folded exploration reads details only for the step it actually names", () => {
  const items = Array.from({ length: 1000 }, (_, i) => ({ ...read("read", "src/" + i, "completed"), itemId: String(i) }));
  let reads = 0;
  const detail = (item: ItemView) => { reads++; return item; };
  summarize(items, detail);
  expect(reads).toBe(0);
  const active = { ...read("read", "src/active.rs", "running"), itemId: "last" };
  expect(summarize([...items, active], detail).object).toBe("active.rs");
  expect(reads).toBe(1);
  summarize([...items, active], detail, undefined, true, true);
  expect(reads).toBe(1);
});

test("an active exploration names the latest running file", () => {
  const active = read("read", "/project/beta.txt", "running");
  const label = exploredSummary([read("read", "/project/alpha.txt", "completed"), active]);
  expect(label.object).toBe("beta.txt");
  expect(label.live).toBe(true);
  expect(label.expandable).toBe(true);
});

test("a stopped read keeps its target and reports its outcome", () => {
  const label = describeItem(read("read", "/project/alpha.txt", "cancelled"), undefined);
  expect(label.object).toBe("alpha.txt");
  expect(label.trailer).toBe(t("step.stopped"));
  expect(label.live).toBe(false);
});

test("a command row names the command alone and says it failed only once opened", () => {
  const failed = { kind: "execCommand", status: "failed", command: "cargo test", exitCode: 1, durationMs: 1200 } as ItemView;
  const closed = (item: ItemView) => describeItem(item, undefined);
  const opened = (item: ItemView) => describeItem(item, undefined, true);
  expect(exploredSummary([failed, read("read", "alpha.txt", "completed")]).trailer).toBeUndefined();
  expect(closed(failed)).toMatchObject({ verb: "Ran", object: "cargo test", trailer: undefined });
  expect(opened(failed)).toMatchObject({ trailer: "failed", trailerTone: "destructive" });
  withLocale("zh-CN", () => expect(opened(failed).trailer).toBe("失败"));
  for (const item of [{ ...failed, status: "cancelled" }, { ...failed, status: "completed", exitCode: 0, outputTail: "error" }] as ItemView[]) {
    expect(closed(item).trailer).toBeUndefined();
    expect(opened(item).trailer).toBeUndefined();
  }
  expect(closed({ ...failed, status: "cancelled" }).verb).toBe("Stopped");
});

test("a call that did not happen says so without being opened", () => {
  const edit = { kind: "editDiff", action: "edit", path: "a.txt", hunks: [], status: "failed" } as unknown as ItemView;
  const call = { kind: "generic", action: "call", tool: "lookup", target: "docs", preview: "", images: [], webResults: [], input: [], parts: [], status: "failed" } as unknown as ItemView;
  for (const item of [read("read", "a.txt", "failed"), edit, call]) {
    expect(describeItem(item, undefined)).toMatchObject({ trailer: "failed", trailerTone: "destructive" });
  }
});

test("the recorded ACP edit keeps one identity as its status changes", () => {
  const byId = new Map<string, ItemView>();
  const labels = agyEdit.map((update) => {
    const status = update.status === "in_progress" ? "running" : update.status;
    byId.set(update.toolCallId, {
      kind: "editDiff", action: "edit", itemId: update.toolCallId, status,
      path: update.locations[0]?.path, hunks: [],
    } as unknown as ItemView);
    return exploredSummary([...byId.values()]);
  });
  expect(labels.map((label) => label.live)).toEqual([true, true, true, false]);
  expect(labels[1]?.object).toBe("alpha.txt");
  expect(labels.at(-1)?.verb).toBe(t("explore.edits.one", { count: 1 }));
});

test("web search uses search verbs and counts in both locales", () => {
  const web = (action: ItemView["action"], status: ItemView["status"]) => ({
    kind: "generic", action, status, tool: "web_search", webSearch: true, target: "Rust Tokio", preview: "", images: [], webResults: [], input: [], parts: [],
  } as unknown as ItemView);
  for (const [locale, running, searched, count, fetched] of [
    ["en", "Searching", "Searched", "Searched the web 2 times", "Fetched"],
    ["zh-CN", "正在搜索", "搜索", "搜索网页 2 次", "获取"],
  ] as const) {
    withLocale(locale, () => {
      const search = web("search", "completed");
      expect(describeItem({ ...search, webResults: [{ url: "https://example.com/a" }] }, undefined).trailer).toBeUndefined();
      expect(describeItem(web("search", "running"), undefined)).toMatchObject({ verb: running, object: "Rust Tokio" });
      expect(describeItem(search, undefined).verb).toBe(searched);
      expect(exploredSummary([search, search]).verb).toBe(count);
      expect(describeItem(web("fetch", "completed"), undefined).verb).toBe(fetched);
    });
  }
});

test("a tool call names the tool and its server", () => {
  const call = (tool: string, target: string, extra: Partial<ItemView> = {}) => describeItem(generic({ tool, target, ...extra }), undefined);
  const pick = (label: ReturnType<typeof describeItem>) => [label.who, label.object];
  expect(pick(call("create_issue", "github"))).toEqual(["create issue", "github"]);
  expect(pick(call("lookup", "parser", { server: "docs" }))).toEqual(["docs · lookup", "parser"]);
  const input = [{ name: "labels", text: "bug", json: false }, { name: "title", text: "Parser keeps spaces", json: false }];
  const issue = call("createIssue", "acme_tracker_acme", { server: "acme_acme_tracker", input });
  expect(pick(issue)).toEqual(["acme tracker · create issue", "Parser keeps spaces"]);
  expect(issue).toMatchObject({ verb: "Called", expandable: true });
  withLocale("zh-CN", () => expect(call("create_issue", "github", { status: "running", server: "github" }).verb).toBe("正在调用"));
  expect(call("context_compaction", "").verb).toBe(t("step.compacted"));
  expect(pick(call("context_compaction", ""))).toEqual([undefined, undefined]);
  const failed = describeItem({
    kind: "generic", action: "call", status: "failed", tool: "context_compaction", preview: "Nothing to compact", images: [], webResults: [], input: [], parts: [],
  } as unknown as ItemView, undefined);
  expect([failed.verb, failed.object]).toEqual([t("step.compactFailed"), "Nothing to compact"]);
});

test("a move names both files without a zero diff", () => {
  const change = {
    kind: "editDiff", action: "move", status: "completed", path: "/p/src/old.rs", newPath: "/p/src/new.rs",
    added: 0, removed: 0, hunks: [],
  } as unknown as ItemView;
  const label = describeItem(change, undefined);
  expect(describeItem(change, undefined, true).object).toBe(t("step.moveTarget", { from: "/p/src/old.rs", to: "/p/src/new.rs" }));
  expect(label.object).toBe(t("step.moveTarget", { from: "old.rs", to: "new.rs" }));
  expect(label.added).toBeUndefined();
  expect(label.removed).toBeUndefined();
});

test("disambiguation spans reads and edits in the current workspace and keeps expanded paths intact", () => {
  const first = read("read", "/project/src/chat/Message.tsx", "completed");
  const move = {
    kind: "editDiff", action: "move", status: "running", path: "src/files/Message.tsx", newPath: "test/files/Message.tsx", hunks: [],
  } as unknown as ItemView;
  const items = [first, { ...first, target: "src/chat/Message.tsx" }, move];
  const paths = { root: "/project", names: traceNames(items, "/project") };
  expect(describeItem(first, undefined, false, false, paths).object).toBe("chat/Message.tsx");
  expect(describeItem(first, undefined, true, false, paths).object).toBe("src/chat/Message.tsx");
  expect(exploredSummary(items, undefined, true, false, paths.root).object).toBe("src/files/Message.tsx → test/files/Message.tsx");
});

test("a settled summary prioritizes changes and commands, retaining their order and counting other calls", () => {
  const items = [
    read("read", "a", "completed"), read("search", "b", "completed"), read("read", "a", "completed"),
    { kind: "execCommand", status: "completed" } as ItemView,
    { kind: "editDiff", action: "edit", path: "src/a", status: "completed" } as ItemView,
    { kind: "editDiff", action: "edit", path: "src/a", status: "completed" } as ItemView,
    { kind: "execCommand", status: "completed" } as ItemView,
  ];
  expect(exploredSummary(items).verb).toBe("Ran 2 commands, Changed 1 file, 3 more");
});

test("read and change summaries each count distinct paths and keep anonymous calls", () => {
  const file = read("read", "src/a", "completed");
  const change = { kind: "editDiff", action: "create", path: "src/a", status: "completed" } as ItemView;
  expect(exploredSummary([
    file, change, file, { ...file, target: "test/a" }, { ...file, target: "" },
    { ...change, action: "edit" }, { ...change, action: "delete", path: "test/a" },
  ]).verb).toBe("Read 3 files, Changed 2 files");
});

test("a worked summary requires a completed change with a known path and counts other commands once", () => {
  const change = { kind: "editDiff", action: "edit", status: "completed", path: "src/Message.tsx" } as ItemView;
  const command = { kind: "execCommand", status: "completed", command: "cargo test" } as ItemView;
  expect(workedSummary([command, { ...change, status: "failed" }, { ...change, path: "" }])).toBeUndefined();
  expect(workedSummary([change, change, command, { ...command, status: "cancelled" }])).toBe("Changed Message.tsx, Ran 1 command");
  expect(workedSummary([change, { ...change, path: "test/Message.tsx" }])).toBe("Changed 2 files");
  withLocale("zh-CN", () => expect(workedSummary([change, command])).toBe("改动 Message.tsx，运行 1 条命令"));
});

test("a live segment keeps the latest success between calls and never animates a failed or waiting action", () => {
  const running = read("read", "src/a", "running");
  const last = { kind: "execCommand", itemId: "cmd", command: "cargo test", program: "cargo", status: "completed", durationMs: 560 } as ItemView;
  const items = [{ ...running, status: "completed" } as ItemView, last];
  expect(exploredSummary(items, undefined, true)).toMatchObject({ verb: "Running", object: "cargo", live: true, trailer: undefined });
  expect(exploredSummary([running, last], undefined, true).object).toBe("a");
  expect(exploredSummary([running, { ...last, status: "pending" }], { itemId: "cmd" } as ApprovalView, true))
    .toMatchObject({ waiting: true, live: false });
  expect(exploredSummary([{ ...last, exitCode: 1 }], undefined, true).live).toBe(false);
  expect(exploredSummary([{ ...last, status: "cancelled" }], undefined, true).live).toBe(false);
  expect(exploredSummary(items).verb).toBe("Read 1 file, Ran 1 command");
});

test("a finished thought reads in whole seconds and drops the duration under half a second", () => {
  const thought = (durationMs: number | null) => ({ kind: "thought", status: "completed", text: "notes", durationMs } as ItemView);
  withLocale("en", () => {
    expect(describeItem(thought(null), undefined)).toMatchObject({ verb: "Thought", object: undefined });
    expect(describeItem(thought(300), undefined)).toMatchObject({ verb: "Thought", object: undefined });
    expect(describeItem(thought(700), undefined)).toMatchObject({ verb: "Thought", object: "1s" });
    expect(describeItem(thought(7040), undefined)).toMatchObject({ verb: "Thought", object: "7s" });
    expect(describeItem(thought(7800), undefined)).toMatchObject({ verb: "Thought", object: "8s" });
    expect(describeItem(thought(18200), undefined)).toMatchObject({ verb: "Thought", object: "18s" });
    expect(describeItem(thought(77000), undefined)).toMatchObject({ verb: "Thought", object: "1m 17s" });
  });
  withLocale("zh-CN", () => {
    expect(describeItem(thought(300), undefined)).toMatchObject({ verb: "已思考", object: undefined });
    expect(describeItem(thought(3200), undefined)).toMatchObject({ verb: "已思考", object: "3 秒" });
  });
});

test("a running thought previews its latest heading or first sentence and hides the preview once opened", () => {
  expect(thoughtLine("**Tracing the reader**\n\nThe loop owns accumulation.\n\n**Pinning the output**\n\nNext")).toBe("Pinning the output");
  expect(thoughtLine("\nThe buffering boundary is Import, not BufReader. A visitor should own each event.")).toBe("The buffering boundary is Import, not BufReader.");
  expect(thoughtLine("I should **carefully** check v1.2 first")).toBe("I should **carefully** check v1.2 first");
  expect(thoughtLine("")).toBe("");
  const running = { kind: "thought", status: "running", text: "Checking the build. Then the tests." } as ItemView;
  expect(describeItem(running, undefined)).toMatchObject({ verb: "Thinking", object: "Checking the build.", live: true, expandable: true });
  expect(describeItem(running, undefined, true).object).toBeUndefined();
  expect(describeItem({ ...running, text: "" }, undefined)).toMatchObject({ verb: "Thinking", object: undefined, expandable: false });
});

test("a segment summary leaves thoughts out unless it holds nothing else", () => {
  const thought = { kind: "thought", status: "completed", text: "" } as ItemView;
  const mixed = exploredSummary([thought, read("read", "a", "completed"), thought, read("read", "b", "completed")]);
  expect(mixed.verb).toBe(t("explore.reads.other", { count: 2 }));
  expect(exploredSummary([thought, thought]).verb).toBe(t("explore.thoughts.other", { count: 2 }));
  const live = exploredSummary([read("read", "a", "completed"), { ...thought, status: "running", text: "Comparing both paths." }]);
  expect(live).toMatchObject({ verb: "Thinking", object: "Comparing both paths.", live: true, expandable: true });
  const opened = exploredSummary([read("read", "a", "completed"), { ...thought, status: "running", text: "Comparing both paths." }], undefined, true, true);
  expect(opened).toEqual({ verb: "Read 1 file", live: false, expandable: true });
});

test("an open group keeps one summary while its calls start, wait and finish", () => {
  const calls = (status: ItemView["status"]) => [read("read", "a", status), read("read", "b", status), read("list", "src", "completed")];
  expect(exploredSummary(calls("running"), undefined, true).object).toBe("b");
  const done = exploredSummary(calls("completed"), undefined, false, true);
  expect(done).toEqual({ verb: "Read 2 files, Listed 1 directory", live: false, expandable: true });
  for (const status of ["running", "completed"] as const) expect(exploredSummary(calls(status), undefined, true, true)).toEqual(done);
  expect(exploredSummary(calls("pending"), { itemId: "" } as ApprovalView, true, true)).toEqual(done);
});

test("zh-CN trace labels compose full lines cleanly across step kinds", () => {
  withLocale("zh-CN", () => {
    expect(describeItem({
      kind: "readSearch", action: "search", target: "parse_line", status: "completed",
      preview: "", locations: [],
    } as unknown as ItemView, undefined)).toMatchObject({
      verb: "搜索", object: "parse_line", trailer: undefined,
    });
    expect(describeItem(read("list", "src", "running"), undefined)).toMatchObject({
      verb: "正在查看", object: "src", live: true,
    });
    expect(describeItem({
      kind: "execCommand", command: "cargo test", status: "pending",
    } as ItemView, { itemId: "cmd", action: "execute" } as ApprovalView)).toMatchObject({
      verb: "等待批准运行", object: "cargo test", waiting: true,
    });
    expect(describeItem({
      kind: "execCommand", command: "cargo test", status: "cancelled",
    } as ItemView, undefined)).toMatchObject({ verb: "已停止", object: "cargo test" });
    expect(describeItem({
      kind: "delegation", agentId: "fake", target: "Review parser", taskStatus: "cancelled",
    } as ItemView, undefined)).toMatchObject({ verb: "委派", object: "Review parser", trailer: "已停止" });
    expect(describeItem({
      kind: "delegation", agentId: "fake", target: "Review parser", taskStatus: "interrupted",
    } as ItemView, undefined)).toMatchObject({ verb: "委派", object: "Review parser", trailer: "已中断" });
    expect(describeItem({
      kind: "userMsg", text: "Reviewed all cases.", wake: true, wokenBy: [{ threadId: "a", title: "Review", status: "failed", text: "" }],
    } as unknown as ItemView, undefined)).toMatchObject({ verb: "收到子任务结果", object: "Review", trailer: "失败" });
    expect(describeItem({
      kind: "question", status: "cancelled", questions: [{ id: "q", header: "Scope", question: "Which tests?", options: [], multiSelect: false }], answers: [],
    } as unknown as ItemView, undefined)).toMatchObject({ verb: "提问", object: "Which tests?", trailer: "已取消" });
    const summary = exploredSummary([
      read("read", "a", "completed"),
      read("list", "src", "completed"),
      { kind: "execCommand", status: "failed" } as ItemView,
      { kind: "delegation", agentId: "fake", target: "Review", taskStatus: "completed" } as ItemView,
    ]);
    expect(summary.verb).toBe("运行 1 条命令，委派 1 个子任务，另有 2 项");
    expect(summary.trailer).toBe(undefined);
  });
});


test("dispatch completion and task completion have distinct states", () => {
  expect(childStatus({ kind: "generic", tool: "spawnAgent", status: "completed" } as ItemView)).toBe("dispatched");
  expect(childStatus({ kind: "generic", tool: "Agent", status: "completed" } as ItemView)).toBe("completed");
  expect(childStatus({ kind: "delegation", taskStatus: "completed" } as ItemView, { status: "running" } as ThreadView)).toBe("completed");
});

test("s1 orchestration tools read as one sentence without the tool name", () => {
  const item = { kind: "generic", tool: "orchestrator_capabilities", target: "s1code", status: "completed", preview: "", images: [], webResults: [], input: [], parts: [] } as unknown as ItemView;
  const text = describeItem(item, undefined);
  expect([text.verb, text.object]).toEqual(["Got orchestration capabilities", undefined]);
  const claude = { ...item, tool: "s1_thread_list", target: "s1code", status: "running" } as ItemView;
  expect(describeItem(claude, undefined).verb).toBe("Listing chats");
  for (const tool of ["mcp__s1code__s1_project_list", "s1_project_list", "s1_workspace_list"]) {
    expect(describeItem({ ...item, tool } as ItemView, undefined).verb).toBe("Listed workspaces");
  }
  const browser = { ...item, tool: "preview_open", server: "s1code" };
  withLocale("en", () => expect(describeItem(browser, undefined).verb).toBe("Opened a browser tab"));
  withLocale("zh-CN", () => expect(describeItem(browser, undefined).verb).toBe("已打开浏览器标签页"));
  withLocale("en", () => expect(describeItem({ ...browser, browserShown: true }, undefined).verb).toBe("Showed a page"));
  withLocale("zh-CN", () => expect(describeItem({ ...browser, browserShown: true }, undefined).verb).toBe("展示了页面"));
  const other = { ...item, tool: "lookup", target: "docs" } as ItemView;
  expect(describeItem(other, undefined)).toMatchObject({ verb: "Called", who: "lookup", object: "docs" });
});

test("only running subagents count as active", () => {
  expect(subagentActive({ kind: "delegation", taskStatus: "running" } as ItemView)).toBe(true);
  expect(subagentActive({ kind: "delegation", taskStatus: "completed" } as ItemView)).toBe(false);
  expect(subagentActive({ kind: "generic", tool: "subAgent", action: "delegate", status: "completed" } as ItemView)).toBe(false);
});

test("a restart continuation is a localized system step", () => {
  const item = { kind: "system", systemCode: "restartContinuation" } as ItemView;
  withLocale("en", () => expect(describeItem(item, undefined).verb).toBe("Resumed after s1code restarted"));
  withLocale("zh-CN", () => expect(describeItem(item, undefined).verb).toBe("s1code 重启后已继续对话"));
});

test("system failures disclose persisted detail in both locales", () => {
  const item = {
    kind: "system", systemCode: "agentError", systemDetail: "Connection closed mid-response",
  } as ItemView;
  for (const [locale, title] of [["en", "The agent reported an error"], ["zh-CN", "智能体发生错误"]] as const) {
    withLocale(locale, () => {
      expect(describeItem(item, undefined)).toMatchObject({ verb: title, expandable: true });
      expect(describeItem({ ...item, systemDetail: undefined }, undefined).expandable).toBe(false);
    });
  }
});


test("agent availability failures point to the Agents page in both locales", () => {
  for (const [code, en, zh] of [
    ["agentDisabled", "This agent is turned off. Turn it on in Settings › Agents.", "此智能体已停用。请在设置 › 智能体中启用。"],
    ["agentNotFound", "This agent is no longer set up. Add it again in Settings › Agents.", "此智能体已移除。请在设置 › 智能体中重新添加。"],
    ["agentNotInstalled", "This agent is not installed. Check its command in Settings › Agents.", "此智能体尚未安装。请在设置 › 智能体中检查命令。"],
  ] as const) {
    const item = { kind: "system", systemCode: code } as ItemView;
    withLocale("en", () => expect(describeItem(item, undefined).verb).toBe(en));
    withLocale("zh-CN", () => expect(describeItem(item, undefined).verb).toBe(zh));
  }
});

test("a running command names only its program and a finished one shows the command", () => {
  const command = "cd app && cargo test -p s1-protocol\n  --quiet";
  const running = { kind: "execCommand", command, program: "cargo", status: "running" } as ItemView;
  expect(describeItem(running, undefined)).toMatchObject({ verb: "Running", object: "cargo", live: true });
  expect(describeItem({ ...running, program: null }, undefined)).toMatchObject({ verb: "Running", object: "command" });
  expect(describeItem({ ...running, status: "completed", exitCode: 0 }, undefined)).toMatchObject({ verb: "Ran", object: command, live: false });
});

test("a question step names every question", () => {
  const questions = [
    { id: "a", header: "Cases", question: "Which cases?", options: [], multiSelect: false },
    { id: "b", header: "Notes", question: "What else?", options: [], multiSelect: false },
  ];
  expect(describeItem({ kind: "question", status: "running", questions, answers: [] } as unknown as ItemView, undefined).object)
    .toBe("Which cases? · What else?");
});

test("a tool search says what it looked for and what it found", () => {
  const search = (query: string, names: string[], extra: Partial<ItemView> = {}) => describeItem(generic({
    tool: "ToolSearch", toolSearch: true, target: query, foundTools: names.map((name) => ({ server: "acme_tracker", name })), ...extra,
  }), undefined);
  expect(search("issue tracker", ["create_issue"])).toMatchObject({ verb: "Searched for tools", object: "issue tracker", trailer: undefined, expandable: true });
  expect(search("quantum", [])).toMatchObject({ object: "quantum", trailer: "none found", expandable: false });
  expect(search("select:mcp__acme_tracker__create_issue", ["create_issue"])).toMatchObject({ verb: "Loaded tools", object: "acme tracker · create issue" });
  const running = { status: "running", foundTools: undefined } as const;
  expect(search("select:Read,mcp__s1code__s1_thread_read", [], running)).toMatchObject({ verb: "Loading tools", object: "read, s1code · thread read" });
  expect(search("s1code", ["ci_logs"], { tool: "tool_search" })).toMatchObject({ verb: "Searched for tools", object: undefined });
  withLocale("zh-CN", () => expect(search("议题", [])).toMatchObject({ verb: "搜索工具", trailer: "没有找到" }));
});

test("every s1code tool has its own sentence", () => {
  const vague = s1Catalog.map(({ name }) => name).filter((name) => !["tool_search", "tool_call"].includes(name) && !describesS1Tool(name));
  expect(vague).toEqual([]);
  const post = generic({ tool: "project_post", server: "s1code", target: "s1code", input: [{ name: "title", text: "Shipped", json: false }] });
  expect(describeItem(post, undefined)).toMatchObject({ verb: "Posted a project update", object: "Shipped" });
  withLocale("zh-CN", () => expect(describeItem(post, undefined).verb).toBe("已发布项目动态"));
});

test("an agent's own helper tools read as sentences", () => {
  const verb = (tool: string) => describeItem(generic({ tool }), undefined).verb;
  expect(["Skill", "TaskStop", "job_output", "CronCreate"].map(verb)).toEqual([
    "Used a skill", "Requested a stop for a background task", "Read background output", "Created a scheduled run",
  ]);
  expect(describeItem(generic({ tool: "Skill", target: "verify" }), undefined).object).toBe("verify");
  expect(describeItem(generic({ tool: "ExitWorktree", preview: "{}" }), undefined).expandable).toBe(false);
  expect(describeItem(generic({ tool: "ExitWorktree" }), undefined)).toMatchObject({ verb: "Called", who: "exit worktree" });
});

test("a message that woke the chat says why it arrived", () => {
  const wake = (wokenBy: Partial<ChatOutcomeView>[], text = "Update") => describeItem({
    kind: "userMsg", wake: true, text, wokenBy: wokenBy.map((outcome) => ({ threadId: "missing", title: "Review", text: "", ...outcome })),
  } as unknown as ItemView, undefined);
  expect(wake([{ status: "completed" }, { status: "completed", title: "Test" }])).toMatchObject({
    verb: "Delegated results arrived", object: "Review and Test", trailer: undefined, expandable: true,
  });
  for (const [status, trailer] of [["failed", "failed"], ["cancelled", "stopped"], ["interrupted", "interrupted"]] as const) {
    expect(wake([{ status: "completed" }, { status }])).toMatchObject({ trailer, trailerTone: "destructive" });
  }
  expect(wake([{ title: "" }])).toMatchObject({ verb: "A subtask needs an answer", object: "1 subagent" });
  expect(wake([{ status: "running" }]).verb).toBe("Continued after an update");
  expect(wake([], "The routine is due.")).toMatchObject({ verb: "Continued after an update", object: "The routine is due." });
});
