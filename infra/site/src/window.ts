import { AGENTS, tasks, type Agent } from "./agents.ts";
import { icon, logo, wordmark, type Translate } from "./ui.ts";

export type Scene = "project" | "chat" | "machines";
type Status = "run" | "new" | "need" | "";

const dot = (status: Status) => `<i class="st ${status}"></i>`;
const row = (status: Status, name: string, age = "", current = false) =>
  `<div class="r${current ? " on" : ""}">${dot(status)}<span>${name}</span>${age ? `<em>${age}</em>` : ""}</div>`;
const entry = (mark: string, name: string, after = "", current = false) =>
  `<div class="r${current ? " on" : ""}">${mark}<span>${name}</span>${after}</div>`;

const sidebar = (t: Translate, scene: Scene) => {
  const task = tasks(t);
  return `<div class="side"><div class="top"><i></i><i></i><i></i>${wordmark(null)}${icon("sidebar")}</div>${entry(icon("new-chat"), t("New chat", "新对话"))}${entry(icon("search"), t("Search", "搜索"))}${entry(icon("check-circle"), t("Review", "审阅"))}<div class="g"><span>${t("Workspaces", "工作区")}</span>${icon("filter")}${icon("workspace-add")}</div>${entry(icon("folder-open"), "s1code")}${row("run", task.claude, "", scene === "chat")}${row("run", task.codex)}${row("run", task.gemini)}${row("new", t("Fix the tab order", "修正 Tab 顺序"), "4m")}${entry(`<b class="pj">${icon("project")}</b>`, t("Parser quality", "解析器质量"), "", scene === "project")}${row("run", t("Find inputs that break it", "找出会出错的输入"))}${entry(icon("folder-open"), "relay", icon("cloud"))}${row("run", task.deepseek)}${row("need", t("Rotate the signing key", "轮换签名密钥"))}${row("", t("Cap the retry delay", "限制重试间隔"), "2h")}</div>`;
};

const composer = (placeholder: string, busy: boolean) =>
  `<div class="cmp"><span class="o">${icon("plus")}</span><span>${placeholder}</span><span class="o${busy ? " go" : ""}">${busy ? "" : icon("arrow-up")}</span></div><div class="ft"><span>${icon("laptop")}s1code</span><span>${icon("branch")}fix-reconnect</span><span>${logo("claude")}Opus</span></div>`;

const CODE = `<span class="kw">async fn</span> <span class="fn">resume</span>(&amp;mut self, thread: ThreadId) -&gt; Result&lt;()&gt; {
    <span class="kw">let</span> from = self.<span class="fn">last_acked</span>(thread);
    self.<span class="fn">replay</span>(thread, from).<span class="kw">await</span>?;
    self.<span class="fn">subscribe</span>(thread).<span class="kw">await</span>
}`;

const step = (verb: string, object: string) => `<div class="gr"><b>${verb}</b>${object}</div>`;

const answer = (t: Translate) => [
  `<p>${t("The client resubscribed before it replayed the events it had missed, so anything sent in between was lost. I moved the replay first, starting from the last acknowledged sequence.", "客户端先重新订阅，再补发错过的事件，所以中间发来的内容都丢了。我把补发提前，从最后确认的序号开始。")}</p>`,
  step(t("Edited", "编辑"), "session.rs"),
  `<div class="cb">${CODE}</div>`,
  step(t("Ran", "运行"), "cargo test -p s1-client-core"),
  `<p>${t("All 12 tests pass, and a new one covers a drop in the middle of a turn. Two other drivers used the same order, so I fixed those as well.", "12 个测试全部通过，其中一个新测试覆盖了一轮进行到一半时断线的情况。另外两个驱动用了同样的顺序，也一起改了。")}</p>`,
  step(t("Read", "读取"), "crates/s1-acp/src/session.rs"),
  `<p>${t("The retry path still logs twice when the socket closes during the handshake. It is harmless and worth a separate change.", "重试路径在握手阶段断开时仍会记两次日志，不影响结果，建议单独处理。")}</p>`,
];

const file = (name: string, added: number, removed: number) =>
  `<div class="fh">${name}<em>+${added}</em>${removed ? `<s>−${removed}</s>` : ""}</div>`;
const code = (kind: "a" | "d" | "", line: number, text: string) =>
  `<div class="x ${kind}" data-n="${line}">${text}</div>`;

const TEST = [
  "#[tokio::test]",
  "async fn a_drop_mid_turn_",
  "    keeps_every_event() {",
  "  let mut link = Link::new();",
  "  link.send(turn(3)).await;",
  "  link.cut().await;",
  "  link.send(turn(4)).await;",
  "  let got = link.resume()",
  "      .await.unwrap();",
  "  assert_eq!(got.len(), 7);",
  "}",
];

const diff = () =>
  [
    file("session.rs", 3, 2),
    code("", 41, "async fn resume(&amp;mut self,"),
    code("d", 42, "  self.subscribe(thread)"),
    code("d", 43, "  self.replay(thread, seen)"),
    code("a", 42, "  let from = self.last_acked("),
    code("a", 43, "  self.replay(thread, from)"),
    code("a", 44, "  self.subscribe(thread)"),
    code("", 45, "}"),
    file("tests/session.rs", 18, 0),
    ...TEST.map((text, i) => code("a", 88 + i, text)),
    file("s1-acp/src/session.rs", 2, 2),
    code("d", 310, "  self.subscribe().await?;"),
    code("a", 310, "  self.replay(from).await?;"),
  ].join("");

const panel = (tabs: string[], body: string) =>
  `<div class="pa"><div class="tb">${tabs.map((tab, i) => (i ? `<span>${tab}</span>` : `<b>${tab}</b>`)).join("")}</div>${body}</div>`;

const post = (avatar: string, title: string, text: string, extra = "") =>
  `<div class="fd">${avatar}<b class="title">${title}</b><p>${text}</p>${extra}</div>`;
const by = (agent: Agent) => `<span class="av q">${logo(AGENTS[agent].logo)}</span>`;
const option = (title: string, text: string) =>
  `<button class="op" type="button"><b>${title}</b><small>${text}</small></button>`;
const thread = (name: string, result: string) =>
  `<div class="hk">${icon("chat")}<b>${name}</b><span>${result}</span></div>`;

const SCENES: Record<Scene, (t: Translate) => string> = {
  chat: (t) =>
    `<div class="mn"><div class="hd">${tasks(t).claude}${icon("laptop")}</div><div class="ch" data-stream><div class="me">${t("Events get lost when the socket drops mid-turn. Find out why and fix it.", "一轮进行到一半断线时会丢事件，查出原因并修好。")}</div>${answer(t).join("")}</div>${composer(t("Queue a follow-up", "排队下一条"), true)}</div>${panel([t("Changes", "改动"), t("Files", "文件"), t("Terminal", "终端")], `<div class="df">${diff()}</div>`)}`,
  project: (t) =>
    `<div class="mn"><div class="hd"><span class="pn"><span class="pi">${icon("project")}</span>${t("Parser quality", "解析器质量")}</span></div><div class="ch"><div class="me">${t("Find every input that breaks the .env parser and fix it. Ask before you merge.", "找出所有会让 .env 解析出错的输入并修好，合并前先问我。")}</div><div class="gr">${t("Worked for 6m 12s", "用时 6 分 12 秒")}</div><p>${t("Three suspects are real bugs. They are fixed and covered by tests, but the fix exposed a fourth one, so I started another chat for it.", "三处疑点都是真问题，已修好并补了测试。但修复带出了第四个问题，我另开了一个对话去处理。")}</p>${thread(t("Find inputs that break it", "找出会出错的输入"), t("3 reproduced and fixed", "3 个都已复现并修好"))}${thread(t("Reject UTF-16 files", "拒绝 UTF-16 文件"), t("Pushed, 15 tests pass", "已推送，15 个测试通过"))}<p>${t("Both are done, and all 15 tests pass.", "两件事都做完了，15 个测试全部通过。")} <b>${t("Merge to main?", "要合并到 main 吗？")}</b></p></div>${composer(t("Message Parser quality", "给「解析器质量」发消息"), false)}</div>${panel([t("Activity", "动态"), t("Library", "资料"), t("Chats", "对话")], `${post(`<span class="av">${icon("project")}</span>`, t("All four bad inputs are fixed and 15 tests pass. Merge to main?", "4 类出错输入都修好了，15 个测试通过。要合并到 main 吗？"), t("Lines with an empty key are now rejected.", "合并后，空键的行会被拒绝。"), option(t("Merge to main", "合并到 main"), t("Takes effect right away", "修复立即生效")) + option(t("Not yet", "先不合并"), t("Keep the branch", "分支保留")))}${post(by("codex"), t("UTF-16 files now fail clearly", "UTF-16 文件现在会明确报错"), t("Nothing is imported from them, and the exit code is 1.", "一条也不导入，退出码为 1。"))}${post(by("claude"), t("Three inputs reproduced", "复现了 3 个出错输入"), t("Empty key, byte order mark, broken encoding.", "空键、BOM、编码损坏。"))}`)}`,
  machines: (t) => {
    const machine = (mark: string, name: string, state: string, status: Status) =>
      `<div class="ma">${icon(mark)}<span><b>${name}</b>${state}</span>${dot(status)}</div>`;
    return `<div class="mn"><div class="hd">${t("Machines", "机器")}</div><div class="ch list">${machine("laptop", t("This Mac", "这台 Mac"), t("3 chats working", "3 个对话在跑"), "run")}${machine("cloud", "Mac mini", t("S1 Connect, 1 chat working", "S1 Connect，1 个对话在跑"), "run")}${machine("terminal", "build-01", t("SSH, needs you", "SSH，等你处理"), "need")}${machine("terminal", "gpu-box", t("Tailscale, idle", "Tailscale，空闲"), "")}<div class="add">${icon("plus")}${t("Add machine", "添加机器")}</div></div></div>`;
  },
};

export const appWindow = (t: Translate, scene: Scene) =>
  `<div class="win ${scene}">${sidebar(t, scene)}${SCENES[scene](t)}</div>`;
