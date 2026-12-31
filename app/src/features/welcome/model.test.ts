import { expect, test } from "nsh/test";
import type { AgentView, ProjectCandidateView, ProviderHealthView } from "../../store/types";
import type { SentenceLine } from "../../ui/Sentence";
import {
  actsOf,
  agentState,
  askOf,
  asksHere,
  compose,
  fixLinks,
  found,
  idle,
  inked,
  noteOf,
  ordered,
  sentence,
  shelves,
  slot,
  stageOf,
  type Ask,
  type Draft,
  type Flow,
  type Found,
  type Machine,
  type Phrases,
  type Scene,
} from "./model";

const DAY = 86_400_000;
const NOW = 1_800_000_000_000;

const health = (patch: Partial<ProviderHealthView>): ProviderHealthView =>
  ({ state: "ready", installed: true, executable: "/bin/agent", authStatus: "authenticated", ...patch }) as ProviderHealthView;

const agent = (id: string, patch: Partial<AgentView> = {}): AgentView =>
  ({ agentId: id, kind: id, name: id, enabled: true, available: true, status: "ready", probePending: false, health: health({}), ...patch }) as AgentView;

const missing = (id: string) =>
  agent(id, { available: false, status: "notInstalled", health: health({ state: "error", installed: false, executable: undefined, authStatus: "unknown", message: "cliMissing" }) });

const entry = (id: string, state: Found["state"], patch: Partial<Found> = {}): Found =>
  ({ id, kind: id as Found["kind"], name: id, state, ask: null, fresh: false, late: false, version: null, ...patch });

const flow = (patch: Partial<Flow>): Flow => ({ ...idle, ...patch });

const scene = (patch: Partial<Scene>): Scene =>
  ({ offline: false, retrying: false, stuck: false, looking: false, agents: [], machines: [], installHere: false, history: "ok", historyLate: false, ...patch });

const machine = (patch: Partial<Machine>): Machine =>
  ({ id: "m1", name: "Studio", state: "online", agents: [{ kind: "claude", name: "Claude Code" }], projects: 4, detail: "", ...patch });

const phrases: Phrases = {
  agents: `Use ${slot("agents")},`,
  and: "and",
  comma: ",",
  more: (rest) => `and ${rest} more`,
  bring: `bring my ${slot("projects")},`,
  alone: `${slot("projects")},`,
  later: `${slot("projects")},`,
  start: `start in ${slot("projects")},`,
  connect: `connect my ${slot("machines")},`,
  connectSeveral: `connect ${slot("machines")},`,
  mode: `${slot("mode")}.`,
  end: ".",
  remote: [`Connect my ${slot("machines")},`, `use its ${slot("agents")},`, `and pick up its ${slot("projects")}.`],
  offline: "The service is not running.",
  stuck: "The service still is not running.",
  reading: "recent workspaces",
  project: (name) => `${name} project`,
  projects: (count) => `${count} recent workspaces`,
  noProjects: "leave my projects",
  pickLater: "pick a workspace later",
  computers: (count) => `my ${count} other computers`,
  theirProjects: (count) => `${count} projects`,
  modes: { approvalRequired: "ask me first", autoAcceptEdits: "ask before commands", auto: "ask when risky", fullAccess: "just do it" },
  captions: {
    signin: "Needs sign-in", old: "Out of date", unknown: "No answer", checking: "Checking", downloading: "Downloading", verifying: "Verifying",
    terminal: "Waiting below", updating: "Updating", failed: "Not finished",
  },
  asking: { wait: "Starting", page: "Waiting for your browser", open: "Waiting for your browser", paste: "Waiting for your browser", code: "Waiting for your browser", key: "Waiting for a key", checking: "Verifying sign-in" },
};

const draft = (patch: Partial<Draft>): Draft =>
  ({ scene: scene({}), spaced: true, phrases, chosen: [], shelved: 0, folder: null, mode: "approvalRequired", ...patch });

const read = (lines: SentenceLine[]) =>
  lines.map((line) => line.units.map((unit) => [unit.lead, unit.blank ? "___" : `${unit.text}${unit.tail ?? ""}`].filter(Boolean).join(" ")).join(" "));

const candidate = (path: string, patch: Partial<ProjectCandidateView> = {}): ProjectCandidateView =>
  ({ path, title: path, sources: ["claude"], alreadyImported: false, threadCount: 12, recentThreadCount: 5, lastActiveAt: NOW - DAY, git: { remote: "x" }, ...patch }) as ProjectCandidateView;

test("an agent that is not on this computer is never listed, and one that is says what it needs", () => {
  expect(found(missing("codex"), idle)).toBe(null);
  expect(found(agent("claude", { enabled: false }), idle)).toBe(null);
  expect(found(agent("claude", { status: "disabled" }), idle)).toBe(null);
  expect(found(agent("claude", { health: health({ state: "disabled" }) }), idle)).toBe(null);
  expect(agentState(agent("claude"), idle)).toBe("ready");
  expect(agentState(agent("codex", { status: "unauthenticated", health: health({ authStatus: "unauthenticated", message: "signInRequired" }) }), idle)).toBe("signin");
  expect(agentState(agent("grok", { health: health({ state: "error", message: "versionUnsupported" }) }), idle)).toBe("old");
  expect(agentState(agent("pi", { health: health({ state: "warning", authStatus: "unknown", message: "checkIncomplete" }) }), idle)).toBe("unknown");
  expect(agentState(agent("agy", { probePending: true, health: health({ state: "error" }) }), idle)).toBe("checking");
  expect(agentState(agent("pi", { health: health({ installed: false, executable: "/opt/pi" }) }), idle)).toBe("unknown");
});

test("a list without health details falls back to the reported status", () => {
  expect(found(agent("codex", { health: undefined, status: "notInstalled" }), idle)).toBe(null);
  expect(agentState(agent("codex", { health: undefined, status: "unauthenticated" }), idle)).toBe("signin");
  expect(agentState(agent("codex", { health: undefined, status: "ready" }), idle)).toBe("ready");
});

test("an install started here shows its progress, and a failure only on the agent it was started for", () => {
  expect(agentState(missing("claude"), flow({ install: "downloading", fresh: true }))).toBe("downloading");
  expect(agentState(missing("claude"), flow({ install: "verifying", fresh: true }))).toBe("verifying");
  expect(agentState(missing("claude"), flow({ failed: true, fresh: true }))).toBe("failed");
  expect(found(missing("claude"), flow({ failed: true }))).toBe(null);
  const signedOut = agent("claude", { health: health({ authStatus: "unauthenticated" }) });
  expect(found(signedOut, flow({ auth: "paste" }))).toMatchObject({ state: "browser", ask: "paste" });
  expect(agentState(signedOut, flow({ terminal: true }))).toBe("terminal");
  expect(found(signedOut, flow({ failed: true }))?.late).toBe(true);
  expect(found(signedOut, idle)?.late).toBe(false);
  expect(found(agent("grok", { health: health({ state: "error", message: "versionUnsupported" }) }), flow({ update: "failed" }))?.late).toBe(true);
});

test("a sign-in shows its panel only when the page needs something entered, read or opened", () => {
  const browser = (acceptsCallback: boolean) => ({ kind: "browser" as const, id: "browser", url: "https://example.com/login", acceptsCallback, secret: false });
  expect(askOf({ phase: "starting", interaction: null }, false)).toBe("wait");
  expect(askOf({ phase: "waiting", interaction: browser(false) }, true)).toBe("page");
  expect(askOf({ phase: "waiting", interaction: browser(false) }, false)).toBe("open");
  expect(askOf({ phase: "waiting", interaction: browser(true) }, true)).toBe("paste");
  expect(askOf({ phase: "waiting", interaction: { ...browser(false), kind: "deviceCode", userCode: "QK7P-2MXD" } }, true)).toBe("code");
  expect(askOf({ phase: "waiting", interaction: { kind: "credentials", id: "apiKey", field: "apiKey", acceptsCallback: false, secret: true } }, true)).toBe("key");
  expect(askOf({ phase: "verifying", interaction: null }, true)).toBe("checking");
  expect((["wait", "page", "open", "paste", "code", "key", "checking"] as const).filter(asksHere)).toEqual(["open", "paste", "code", "key"]);
});

test("the chosen agent leads, other usable agents follow, and agents that need work come last", () => {
  const list = [entry("codex", "signin"), entry("claude", "ready"), entry("grok", "ready"), entry("agy", "old")];
  expect(ordered(list, "grok").map((item) => item.id)).toEqual(["grok", "claude", "codex", "agy"]);
  expect(ordered(list, null).map((item) => item.id)).toEqual(["claude", "grok", "codex", "agy"]);
  expect(ordered(list, "codex").map((item) => item.id)).toEqual(["claude", "grok", "codex", "agy"]);
  const signing = [entry("codex", "signin"), entry("opencode", "old"), entry("pi", "terminal")];
  expect(ordered(signing, null).map((item) => item.id)).toEqual(["pi", "codex", "opencode"]);
  const captions = (agents: Found[]) => sentence(draft({ scene: scene({ agents }) })).lines[0]?.units.flatMap((unit) => unit.caption?.text ?? []);
  expect(captions([entry("pi", "signin"), entry("opencode", "old")])).toEqual(["Needs sign-in", "Out of date"]);
  expect(captions([entry("pi", "terminal"), entry("opencode", "old")])).toEqual(["Waiting below"]);
  const units = sentence(draft({ scene: scene({ agents: ordered(signing, null) }) })).lines[0]?.units;
  expect(units?.slice(1).map((unit) => [unit.text, unit.usable])).toEqual([["pi", 0], ["and 2 more", 0]]);
});

test("the page offers Return only when the sentence can be acted on", () => {
  expect(actsOf(scene({}), false)).toMatchObject({ key: null, links: [{ kind: "others" }, { kind: "locate" }] });
  expect(actsOf(scene({ looking: true }), false).key).toEqual({ kind: "looking" });
  expect(actsOf(scene({ offline: true }), false)).toMatchObject({ key: { kind: "retry", busy: false }, links: [] });
  expect(actsOf(scene({ offline: true, stuck: true }), false).links).toEqual([{ kind: "diagnose" }]);
  expect(actsOf(scene({ offline: true, retrying: true }), false).key).toEqual({ kind: "retry", busy: true });
  const ready = entry("claude", "ready");
  expect(actsOf(scene({ agents: [ready] }), false)).toMatchObject({ key: { kind: "enter", live: true }, links: [] });
  expect(actsOf(scene({ agents: [ready] }), true).key).toEqual({ kind: "enter", live: false });
  expect(actsOf(scene({ agents: [ready], history: "failed" }), false).links).toEqual([{ kind: "reread" }]);
});

test("an agent that needs work takes the key alone and becomes a link beside a usable one", () => {
  const signIn = entry("codex", "signin");
  expect(actsOf(scene({ agents: [signIn] }), false).key).toMatchObject({ kind: "fix", action: "signIn" });
  expect(actsOf(scene({ agents: [entry("codex", "browser", { ask: "page" })] }), false)).toMatchObject({
    key: { kind: "running", action: "signIn" },
    links: [{ link: "reopen" }, { link: "cancel" }],
  });
  const both = actsOf(scene({ agents: [entry("claude", "ready"), signIn] }), false);
  expect(both.key).toEqual({ kind: "enter", live: true });
  expect(both.links).toMatchObject([{ kind: "fix", action: "signIn" }]);
  expect(actsOf(scene({ agents: [signIn] }), false).links).toMatchObject([{ link: "apiKey" }]);
  expect(actsOf(scene({ agents: [entry("pi", "signin")] }), false).links).toEqual([]);
  expect(actsOf(scene({ agents: [entry("claude", "ready"), entry("codex", "downloading")] }), false).links).toMatchObject([{ link: "command" }, { link: "cancel" }]);
  expect(stageOf(scene({ agents: [entry("claude", "ready"), entry("codex", "updating"), signIn] }))).toMatchObject({ kind: "fix", agent: { id: "codex", state: "updating" } });
});

test("each state offers only links that can do something", () => {
  expect(fixLinks(entry("claude", "failed"))).toEqual(["guide", "another"]);
  expect(fixLinks(entry("claude", "signin", { late: true }))).toEqual([]);
  expect(fixLinks(entry("claude", "old"))).toEqual(["guide"]);
  expect(fixLinks(entry("claude", "unknown"))).toEqual(["locate"]);
  expect(fixLinks(entry("claude", "terminal"))).toEqual(["cancel"]);
  expect(fixLinks(entry("claude", "browser", { ask: "page" }))).toEqual(["reopen", "cancel"]);
  for (const ask of ["wait", "open", "paste", "code", "key", "checking"] as const) expect(fixLinks(entry("claude", "browser", { ask }))).toEqual(["cancel"]);
  expect(fixLinks(entry("claude", "updating"))).toEqual([]);
  expect(fixLinks(entry("claude", "ready"))).toEqual([]);
});

test("the sentence names the agents, what comes along and how much to ask", () => {
  const agents = [entry("Claude", "ready"), entry("Codex", "ready")];
  const full = sentence(draft({ scene: scene({ agents }), chosen: ["a", "b", "c"], shelved: 5 }));
  expect(full.full).toBe(true);
  expect(read(full.lines)).toEqual(["Use Claude and Codex,", "bring my 3 recent workspaces,", "ask me first."]);
  expect(read(sentence(draft({ scene: scene({ agents }), chosen: ["relay"], shelved: 5 })).lines)[1]).toBe("bring my relay project,");
  expect(read(sentence(draft({ scene: scene({ agents }), chosen: [], shelved: 5 })).lines)[1]).toBe("leave my projects,");
  expect(read(sentence(draft({ scene: scene({ agents }) })).lines)[1]).toBe("pick a workspace later,");
  expect(read(sentence(draft({ scene: scene({ agents }), folder: "site" })).lines)[1]).toBe("start in site,");
  expect(read(sentence(draft({ scene: scene({ agents }), mode: "fullAccess" })).lines)[2]).toBe("just do it.");
  const many = sentence(draft({ scene: scene({ agents: [...agents, entry("Grok", "ready"), entry("pi", "signin")] }) }));
  expect(read(many.lines)[0]).toBe("Use Claude and 3 more,");
  expect(many.lines[0]?.units.map((unit) => unit.token).filter(Boolean)).toEqual(["agent:Claude", "more"]);
});

test("the sentence stops after the agents until one of them can be used", () => {
  const none = sentence(draft({}));
  expect(none.full).toBe(false);
  expect(read(none.lines)).toEqual(["Use ___"]);
  expect(read(sentence(draft({ scene: scene({ looking: true }) })).lines)).toEqual(["Use"]);
  const signIn = sentence(draft({ scene: scene({ agents: [entry("Codex", "signin")] }) }));
  expect(read(signIn.lines)).toEqual(["Use Codex"]);
  expect(signIn.lines[0]?.units[1]).toMatchObject({ usable: 0, caption: { text: "Needs sign-in" } });
  const fresh = sentence(draft({ scene: scene({ agents: [entry("Claude", "verifying", { fresh: true })] }) }));
  expect(fresh.lines[0]?.units[1]).toMatchObject({ usable: 0.78, caption: { text: "Verifying" } });
  const asked = (ask: Ask) => sentence(draft({ scene: scene({ agents: [entry("Codex", "browser", { ask })] }) })).lines[0]?.units[1]?.caption?.text;
  expect([asked("wait"), asked("page"), asked("code"), asked("checking")]).toEqual(["Starting", "Waiting for your browser", "Waiting for your browser", "Verifying sign-in"]);
  expect(read(sentence(draft({ scene: scene({ offline: true }) })).lines)).toEqual(["The service is not running."]);
});

test("history that is still being read holds the sentence back only for a moment", () => {
  const agents = [entry("Claude", "ready")];
  expect(sentence(draft({ scene: scene({ agents, history: "reading" }) })).full).toBe(false);
  const late = sentence(draft({ scene: scene({ agents, history: "reading", historyLate: true }) }));
  expect(read(late.lines)[1]).toBe("bring my recent workspaces,");
  expect(late.lines[1]?.units.find((unit) => unit.token === "projects")?.mark).toEqual({ busy: true });
});

test("another computer joins the sentence, and leads it when this one has no agent", () => {
  const agents = [entry("Claude", "ready")];
  const joined = sentence(draft({ scene: scene({ agents, machines: [machine({})] }), shelved: 2, chosen: ["a", "b"] }));
  expect(read(joined.lines)).toEqual(["Use Claude,", "bring my 2 recent workspaces,", "connect my Studio,", "ask me first."]);
  const two = sentence(draft({ scene: scene({ agents, machines: [machine({}), machine({ id: "m2", name: "Mini", state: "offline" })] }) }));
  expect(read(two.lines)[2]).toBe("connect my 2 other computers,");
  const denied = sentence(draft({ scene: scene({ agents, machines: [machine({ state: "denied" })] }) }));
  expect(denied.lines.map((line) => line.key)).toEqual(["agents", "projects", "mode"]);
  const far = scene({ machines: [machine({})] });
  expect(read(sentence(draft({ scene: far })).lines)).toEqual(["Connect my Studio,", "use its Claude Code,", "and pick up its 4 projects."]);
  expect(actsOf(far, false)).toMatchObject({ key: { kind: "enter", live: true }, links: [{ kind: "installHere" }] });
  const here = scene({ machines: [machine({})], installHere: true });
  expect(read(sentence(draft({ scene: here })).lines)).toEqual(["Use ___"]);
  expect(actsOf(here, false).links[0]).toMatchObject({ kind: "useRemote", machine: { name: "Studio" } });
});

test("a computer that leads the sentence only says what is known about it", () => {
  const joining = scene({ machines: [machine({ state: "adding", agents: [], projects: 0 })] });
  expect(read(sentence(draft({ scene: joining })).lines)).toEqual(["Connect my Studio"]);
  expect(actsOf(joining, false)).toMatchObject({ key: { kind: "joining", machine: { name: "Studio" } }, links: [{ kind: "installHere" }] });
  expect(noteOf({ scene: joining, rest: null, slow: false, chosen: [], shelved: 0, folder: null, mode: "approvalRequired" })).toBe(null);
  const bare = scene({ machines: [machine({ projects: 0 })] });
  expect(read(sentence(draft({ scene: bare })).lines)).toEqual(["Connect my Studio,", "use its Claude Code."]);
  const empty = scene({ machines: [machine({ agents: [] })] });
  expect(read(sentence(draft({ scene: empty })).lines)).toEqual(["Use ___"]);
  expect(actsOf(empty, false).key).toBe(null);
  const both = scene({ machines: [machine({ id: "m2", name: "Mini", state: "adding", agents: [] }), machine({})] });
  expect(read(sentence(draft({ scene: both })).lines)[0]).toBe("Connect my Studio,");
  expect(actsOf(both, false).key).toEqual({ kind: "enter", live: true });
});

test("words keep the punctuation written beside a slot", () => {
  const units = compose(`use\u00a0${slot("x")}, now`, "w", { x: [{ key: "a", text: "A" }, { key: "b", text: "B" }] });
  expect(units).toEqual([{ key: "a", text: "A", lead: "use", tail: undefined }, { key: "b", text: "B", lead: undefined, tail: "," }, { key: "w0", text: "now" }]);
  expect(inked("后台没有启动。", "o", false).map((unit) => unit.text)).toEqual(["后", "台", "没", "有", "启", "动。"]);
  expect(inked("s1code 的后台", "o", false).map((unit) => unit.text)).toEqual(["s1code", "的", "后", "台"]);
  expect(inked("Not running.", "o", true).map((unit) => unit.text)).toEqual(["Not", "running."]);
});

test("recent Git projects with real use are suggested, the rest stay folded, imported ones are left out", () => {
  const shelf = shelves([
    candidate("old", { lastActiveAt: NOW - 40 * DAY }),
    candidate("quiet", { recentThreadCount: 2 }),
    candidate("plain", { git: undefined }),
    candidate("second", { lastActiveAt: NOW - 3 * DAY }),
    candidate("first", { lastActiveAt: NOW - DAY }),
    candidate("counted", { recentThreadCount: undefined, threadCount: 3, lastActiveAt: NOW - 2 * DAY }),
    candidate("done", { alreadyImported: true }),
  ], NOW);
  expect(shelf.main.map((item) => item.path)).toEqual(["first", "counted", "second"]);
  expect(shelf.rest.map((item) => item.path)).toEqual(["quiet", "plain", "old"]);
});

test("the small print follows what the pointer rests on, then says only what the caption and the key leave out", () => {
  const agents = [entry("claude", "ready"), entry("codex", "signin")];
  const base = { scene: scene({ agents }), rest: null, slow: false, chosen: [{ name: "a", chats: 5 }, { name: "b", chats: 7 }], shelved: 3, folder: null, mode: "auto" as const };
  expect([noteOf(base), noteOf({ ...base, rest: "agent:codex" })]).toEqual([null, null]);
  const fixing = (state: Found["state"], patch: Partial<Found> = {}) => noteOf({ ...base, scene: scene({ agents: [entry("codex", state, patch)] }) });
  for (const agent of [fixing("signin", { late: true }), fixing("old", { version: "0.9.1" }), fixing("unknown"), fixing("downloading"), fixing("terminal"), fixing("failed")]) expect(agent).toMatchObject({ code: "fix", agent: { id: "codex" } });
  expect([fixing("old"), fixing("checking"), fixing("updating")]).toEqual([null, null, null]);
  expect(noteOf({ ...base, rest: "projects" })).toEqual({ code: "projects", count: 2, chats: 12, names: ["a", "b"], more: false });
  expect(noteOf({ ...base, rest: "projects", chosen: [] })).toEqual({ code: "projectsNone" });
  expect(noteOf({ ...base, rest: "projects", shelved: 0 })).toEqual({ code: "folderEmpty" });
  expect(noteOf({ ...base, rest: "projects", shelved: 0, folder: "site" })).toEqual({ code: "folderPicked", name: "site" });
  expect(noteOf({ ...base, rest: "mode" })).toEqual({ code: "mode", mode: "auto" });
  expect(noteOf({ ...base, rest: "skip" })).toEqual({ code: "skip" });
  expect(noteOf({ ...base, rest: "agent:claude" })).toMatchObject({ code: "agentReady", agent: { id: "claude" } });
  const signing = (ask: Ask, rest: string | null = null) => noteOf({ ...base, rest, scene: scene({ agents: [entry("codex", "browser", { ask })] }) });
  for (const ask of ["page", "open", "paste", "code"] as const) expect(signing(ask)).toMatchObject({ code: "fix", agent: { ask } });
  for (const ask of ["wait", "checking"] as const) expect([signing(ask), signing(ask, "agent:codex")]).toEqual([null, null]);
  const calm = { ...base, scene: scene({ agents: [entry("claude", "ready")] }) };
  expect(noteOf(calm)).toBe(null);
  expect(noteOf({ ...calm, scene: scene({ agents: calm.scene.agents, history: "failed" }) })).toEqual({ code: "historyFailed" });
  expect(noteOf({ ...calm, scene: scene({ agents: calm.scene.agents, history: "reading", historyLate: true }) })).toEqual({ code: "historyReading" });
  expect(noteOf({ ...calm, scene: scene({ agents: calm.scene.agents, machines: [machine({ state: "pending" })] }) })).toMatchObject({ code: "machine", machine: { state: "pending" } });
  expect(noteOf({ ...calm, scene: scene({}) })).toEqual({ code: "none" });
  expect(noteOf({ ...calm, scene: scene({ machines: [machine({ state: "offline" })] }) })).toMatchObject({ code: "away" });
  const installing = scene({ machines: [machine({}), machine({ id: "m2", name: "Mini", state: "offline" })], installHere: true });
  expect(noteOf({ ...calm, scene: installing })).toEqual({ code: "none" });
  expect(noteOf({ ...calm, scene: scene({ machines: [machine({})] }) })).toMatchObject({ code: "remoteFirst" });
  expect(noteOf({ ...calm, scene: scene({ offline: true, stuck: true }) })).toEqual({ code: "offline", stuck: true, busy: false });
});
