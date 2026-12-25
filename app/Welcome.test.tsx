import { expect, open, test } from "nsh/test";
import { local, remote } from "./EnvironmentFixtures";
import { missingKeys, wide } from "./LiveTestKit";
import type { AgentView, AuthView, ProjectCandidateView, SessionScanView } from "./src/store/types";

const DAY = 86_400_000;
const NOW = Date.now();

const names = { claude: "Claude Code", codex: "Codex", agy: "Gemini", grok: "Grok Build", opencode: "OpenCode", pi: "pi", dsh: "DeepSeek Harness" } as const;
type Kind = keyof typeof names;
const kinds = Object.keys(names) as Kind[];

const capabilities: AgentView["capabilities"] = {
  permissionModes: ["approvalRequired", "autoAcceptEdits", "auto", "fullAccess"],
  plan: true, steer: true, attachments: true, fileAttachments: true, rollback: true, compact: true, autoCompact: true, stopSubagent: false,
};

const ready = (kind: Kind): AgentView => ({
  capabilities, agentId: kind, kind, name: names[kind], enabled: true, available: true, status: "ready", probePending: false, version: "1.0.0",
  command: kind, efforts: [], models: [], removable: false,
  health: { state: "ready", installed: true, executable: `/usr/local/bin/${kind}`, authStatus: "authenticated", authType: "oauth", authLabel: "", email: "you@example.com" },
});

const signedOut = (kind: Kind): AgentView => ({
  ...ready(kind), available: false, status: "unauthenticated",
  health: { state: "warning", installed: true, executable: `/usr/local/bin/${kind}`, authStatus: "unauthenticated", authType: "", authLabel: "", email: "", message: "signInRequired" },
});

const missing = (kind: Kind): AgentView => ({
  ...ready(kind), available: false, status: "notInstalled", version: null,
  health: { state: "error", installed: false, authStatus: "unknown", authType: "", authLabel: "", email: "", message: "cliMissing" },
});

const roster = (states: Partial<Record<Kind, (kind: Kind) => AgentView>>) => kinds.map((kind) => (states[kind] ?? missing)(kind));

const project = (name: string, chats: number, daysAgo: number): ProjectCandidateView => ({
  path: `/projects/${name}`, title: name, sources: ["claude"], alreadyImported: false, threadCount: chats, recentThreadCount: chats,
  lastActiveAt: NOW - daysAgo * DAY, git: { repository: `you/${name}` },
});

const history: SessionScanView = { candidates: [project("atlas", 12, 1), project("harbor", 5, 3), project("notes", 1, 60)], scannedAt: NOW, truncated: false };
const nothing: SessionScanView = { candidates: [], scannedAt: NOW, truncated: false };

const firstRun = {
  "Client.firstRunWorkspace": { decision: "wizard", persistCompletion: false },
  "Client.onAgents": null,
  "Client.agentSessionScan": nothing,
};

const sentence = (app: Awaited<ReturnType<typeof open>>) => app.accessibility("id:welcome-sentence")?.label;

for (const locale of ["en", "zh-CN"] as const) {
  test(`a computer without agents is asked which account it has and is shown nothing it lacks in ${locale}`, async () => {
    const zh = locale === "zh-CN";
    const app = await open("./App.tsx", {
      reducedMotion: true, platform: "macos", ...wide, storage: { locale },
      modules: { "s1-native": { ...firstRun, "Client.agents": roster({}) } },
    });
    await app.waitFor("id:welcome-install-claude", { timeout: 10000 });
    expect(sentence(app)).toBe(zh ? "用这台电脑上的" : "Use");
    for (const kind of ["claude", "codex", "agy", "grok"]) expect(app.shows(`id:welcome-install-${kind}`)).toBe(true);
    for (const kind of kinds) expect(app.count(`id:sentence-token-agent:${kind}`)).toBe(0);
    expect(app.shows("id:welcome-key")).toBe(false);
    expect(app.shows("id:welcome-skip")).toBe(true);
    const texts = app.texts();
    expect(texts).toContain(zh ? "你平时用哪家的账号？" : "Which account do you already have?");
    for (const status of ["Not installed", "未安装", "Not found", "找不到"]) expect(texts.some((text) => text.includes(status))).toBe(false);
    expect(missingKeys(texts)).toEqual([]);
    await app.press("id:welcome-link-others");
    for (const kind of ["opencode", "pi", "dsh"]) await app.waitFor(`id:welcome-guide-${kind}`);
  });

  test(`installed agents and recent projects fill the sentence in ${locale}`, async () => {
    const zh = locale === "zh-CN";
    const app = await open("./App.tsx", {
      reducedMotion: true, platform: "macos", ...wide, storage: { locale },
      modules: { "s1-native": { ...firstRun, "Client.agents": roster({ claude: ready, codex: ready }), "Client.agentSessionScan": history } },
    });
    await app.waitFor("id:sentence-token-projects", { timeout: 10000 });
    await app.waitUntil(() => sentence(app) === (zh
      ? "用这台电脑上的Claude Code和Codex，带上我最近的2 个项目，动手之前都先问我。"
      : "Use Claude Code and Codex, bring my 2 recent projects, ask me before every step."));
    expect(app.accessibility("id:welcome-key")?.label).toBe(zh ? "进入 s1code" : "Open s1code");
    expect(app.shows("id:welcome-install-agy")).toBe(false);
    expect(missingKeys(app.texts())).toEqual([]);
  });
}

test("the sentence can be changed word by word, and Return carries out what it says", async () => {
  const calls: string[] = [];
  const app = await open("./App.tsx", {
    reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" },
    modules: { "s1-native": {
      ...firstRun,
      "Client.agents": roster({ claude: ready, codex: ready, grok: signedOut }),
      "Client.agentSessionScan": history,
      "Client.createProject": async (_env: string, path: string) => {
        calls.push(`create ${path}`);
        return { ok: true, id: `prj${path}` };
      },
      "Client.agentSessionImport": async (_env: string, id: string, path: string) => {
        calls.push(`import ${id} ${path}`);
        return { importedCount: 12, skippedCount: 0 };
      },
      "Client.updateSettings": async (_env: string, change: string) => {
        calls.push(`settings ${change}`);
        return { ok: true };
      },
    } },
  });
  await app.waitFor("id:sentence-token-projects", { timeout: 10000 });
  await app.waitUntil(() => sentence(app) === "Use Claude Code and 2 more, bring my 2 recent projects, ask me before every step.");
  expect(app.accessibility("id:welcome-key")?.label).toBe("Open s1code");
  expect(app.shows("id:welcome-link-fix-signIn")).toBe(true);

  await app.press("id:sentence-token-more");
  await app.waitFor("id:welcome-agents");
  for (const kind of ["claude", "codex", "grok"]) expect(app.shows(`id:welcome-agent-${kind}`)).toBe(true);
  for (const kind of ["agy", "opencode", "pi", "dsh"]) expect(app.count(`id:welcome-agent-${kind}`)).toBe(0);
  expect(app.shows("id:welcome-fix-grok")).toBe(true);
  await app.press("id:welcome-agent-codex");
  await app.waitFor("id:welcome-agents", { state: "gone" });
  await app.waitUntil(() => sentence(app)?.startsWith("Use Codex and 2 more,") === true);

  await app.press("id:sentence-token-projects");
  await app.waitFor("id:welcome-projects");
  expect(app.accessibility("id:welcome-project-/projects/atlas")?.checked).toBe("true");
  expect(app.shows("id:welcome-project-/projects/notes")).toBe(false);
  await app.press("id:welcome-project-/projects/harbor");
  await app.waitUntil(() => sentence(app)?.includes("bring my atlas project,") === true);
  await app.keyboard.press("enter");
  await app.waitFor("id:welcome-projects", { state: "gone" });
  expect(app.shows("id:welcome-layer")).toBe(true);

  await app.press("id:sentence-token-mode");
  await app.waitFor("id:welcome-modes");
  await app.press("id:welcome-mode-auto");
  await app.waitFor("id:welcome-modes", { state: "gone" });
  await app.waitUntil(() => sentence(app) === "Use Codex and 2 more, bring my atlas project, ask me only when it's risky.");

  await app.press("id:welcome-key");
  await app.waitFor("id:welcome-layer", { state: "gone" });
  await app.waitUntil(() => calls.some((call) => call.startsWith("import ")));
  await app.waitFor("id:new-input");
  expect(calls.filter((call) => !call.startsWith("settings "))).toEqual(["create /projects/atlas", "import prj/projects/atlas /projects/atlas"]);
  const saved = calls.filter((call) => call.startsWith("settings ")).join("\n");
  expect(saved).toContain('"permission_mode":"auto"');
  expect(saved).toContain('"agent_id":"codex"');
});

test("an agent that is installed but signed out takes the key until it is fixed", async () => {
  const app = await open("./App.tsx", {
    reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" },
    modules: { "s1-native": { ...firstRun, "Client.agents": roster({ codex: signedOut }) } },
  });
  await app.waitFor("id:sentence-token-agent:codex", { timeout: 10000 });
  expect(sentence(app)).toBe("Use Codex");
  await app.waitUntil(() => app.accessibility("id:welcome-key")?.label === "Sign in to Codex");
  const texts = app.texts();
  expect(texts).toContain("Needs sign-in");
  expect(texts).toContain("Needs sign-in");
  expect(app.shows("id:welcome-note")).toBe(false);
  expect(app.count("id:sentence-token-projects")).toBe(0);
  expect(app.shows("id:welcome-install-claude")).toBe(false);
});

const LOGIN = "https://example.com/login";
const noSignIn: AuthView = { revision: 1, instanceId: "codex", flowId: null, phase: "idle", methods: [], interaction: null, authorizationUrl: null };
const asking = (interaction: NonNullable<AuthView["interaction"]>): AuthView =>
  ({ ...noSignIn, revision: 2, flowId: "flow-1", phase: "waiting", interaction, authorizationUrl: LOGIN });

function signIn(first: AuthView) {
  const calls: string[] = [];
  return {
    calls,
    modules: {
      "Client.startProviderAuth": async (_env: string, agent: string, mode: string) => {
        calls.push(`start ${agent} ${mode}`);
        return first;
      },
      "Client.providerAuthState": { ...noSignIn, phase: "succeeded" },
      "Client.cancelProviderAuth": async (_env: string, agent: string, flow: string) => {
        calls.push(`cancel ${agent} ${flow}`);
        return noSignIn;
      },
    },
  };
}

test("signing in opens the page once on this computer and waits without asking for anything", async () => {
  const flow = signIn(asking({ kind: "browser", id: "browser", url: LOGIN, acceptsCallback: false, secret: false }));
  const app = await open("./App.tsx", {
    reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" },
    modules: { "s1-native": { ...firstRun, ...flow.modules, "Client.agents": roster({ codex: signedOut }) } },
  });
  await app.waitUntil(() => app.accessibility("id:welcome-key")?.label === "Sign in to Codex" && app.enabled("id:welcome-key"));
  expect(app.openedUrls()).toEqual([]);
  await app.press("id:welcome-key");
  await app.waitFor("id:welcome-link-reopen");
  expect(app.openedUrls()).toEqual([LOGIN]);
  expect(flow.calls).toEqual(["start codex server"]);
  expect(app.enabled("id:welcome-key")).toBe(false);
  expect(app.shows("id:welcome-auth-codex")).toBe(false);
  expect(app.texts()).toContain("This page continues once you're signed in.");
  expect(app.texts()).toContain("Waiting for your browser…");
  await app.press("id:welcome-link-reopen");
  await app.waitUntil(() => app.openedUrls().length === 2);
  await app.press("id:welcome-link-cancel");
  await app.waitUntil(() => app.accessibility("id:welcome-key")?.label === "Sign in to Codex" && app.enabled("id:welcome-key"));
  expect(flow.calls).toEqual(["start codex server", "cancel codex flow-1"]);
  expect(app.shows("id:welcome-link-reopen")).toBe(false);
});

test("a sign-in that needs a code shows where to read or enter it, and opens nothing by itself in a browser", async () => {
  const flow = signIn(asking({ kind: "browser", id: "browser", url: LOGIN, acceptsCallback: true, secret: false }));
  const app = await open("./App.tsx", {
    reducedMotion: true, platform: "web", ...wide, storage: { locale: "en" },
    modules: { "s1-native": { ...firstRun, ...flow.modules, "Client.agents": roster({ claude: signedOut }) } },
  });
  await app.waitUntil(() => app.accessibility("id:welcome-key")?.label === "Sign in to Claude Code" && app.enabled("id:welcome-key"));
  await app.press("id:welcome-key");
  await app.waitFor("id:welcome-auth-input-claude");
  expect(flow.calls).toEqual(["start claude client"]);
  expect(app.openedUrls()).toEqual([]);
  expect(app.shows("id:welcome-link-reopen")).toBe(false);
  expect(app.shows("id:welcome-link-cancel")).toBe(true);
  const texts = app.texts();
  expect(texts.some((text) => text.includes("then paste the code that page gives you."))).toBe(true);
  expect(texts).not.toContain("Finish signing in on the page that opened.");
  await app.press("id:welcome-auth-open-claude");
  await app.waitUntil(() => app.openedUrls().length === 1);
});

test("Skip opens the app with nothing brought over, and the page can be opened again from Settings", async () => {
  const calls: string[] = [];
  const app = await open("./App.tsx", {
    reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" },
    modules: { "s1-native": {
      ...firstRun,
      "Client.agents": roster({ claude: ready }),
      "Client.agentSessionScan": history,
      "Client.createProject": async (_env: string, path: string) => {
        calls.push(path);
        return { ok: true, id: "prj_1" };
      },
    } },
  });
  await app.waitFor("id:sentence-token-projects", { timeout: 10000 });
  await app.press("id:welcome-skip");
  await app.waitFor("id:welcome-layer", { state: "gone" });
  await app.waitFor("id:nav-settings");
  expect(calls).toEqual([]);
  await app.press("id:nav-settings");
  await app.waitFor("id:settings-nav-about");
  await app.press("id:settings-nav-about");
  await app.waitFor("id:about-open-welcome");
  await app.press("id:about-open-welcome");
  await app.waitFor("id:sentence-token-projects");
  expect(sentence(app)).toBe("Use Claude Code, bring my 2 recent projects, ask me before every step.");
  await app.press("id:welcome-skip");
  await app.waitFor("id:welcome-layer", { state: "gone" });
  expect(calls).toEqual([]);
});

test("other computers on the account join the sentence and can be looked at", async () => {
  const app = await open("./App.tsx", {
    reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" },
    modules: { "s1-native": {
      ...firstRun,
      "Client.environments": [local, ...remote],
      "Client.onEnvironments": null,
      "Client.agents": roster({ claude: ready }),
    } },
  });
  await app.waitFor("id:sentence-token-machines", { timeout: 10000 });
  await app.waitUntil(() => sentence(app) === "Use Claude Code, pick a project later, connect my 3 other computers, ask me before every step.");
  expect(app.count("id:welcome-machine-lab")).toBe(0);
  expect(app.texts()).toContain("3 other computers");
  expect(app.shows("id:welcome-manage")).toBe(true);
  expect(app.count("id:welcome-connect")).toBe(0);
  expect(app.count("id:open-drawer")).toBe(0);
  await app.press("id:sentence-token-machines");
  await app.waitFor("id:welcome-machines");
  for (const id of ["studio", "build", "unlinked"]) expect(app.shows(`id:welcome-machine-${id}`)).toBe(true);
  expect(app.count("id:welcome-machine-lab")).toBe(0);
  const texts = app.texts();
  expect(texts).toContain("Claude Code");
  expect(texts).toContain("Offline, connects when it's back");
  await app.keyboard.press("enter");
  await app.waitFor("id:welcome-machines", { state: "gone" });
  await app.press("id:welcome-key");
  await app.waitFor("id:welcome-layer", { state: "gone" });
});

test("a computer set to Chinese gets a Chinese first page without being asked", async () => {
  const app = await open("./App.tsx", {
    reducedMotion: true, platform: "macos", ...wide, storage: {}, localeSettings: { languages: ["zh-Hans-CN", "en-US"] },
    modules: { "s1-native": { ...firstRun, "Client.agents": roster({ claude: ready }) } },
  });
  await app.waitUntil(() => app.accessibility("id:welcome-key")?.label === "进入 s1code");
});

const keyWanted: AuthView = { ...asking({ kind: "credentials", id: "apiKey", acceptsCallback: false, field: "apiKey", secret: true }), instanceId: "claude", authorizationUrl: null };

test("someone with an API key pastes it instead of signing in, and it is never shown", async () => {
  const calls: string[] = [];
  const app = await open("./App.tsx", {
    reducedMotion: true, platform: "macos", ...wide, storage: { locale: "en" },
    modules: { "s1-native": {
      ...firstRun,
      "Client.agents": roster({ claude: signedOut }),
      "Client.startProviderAuth": async (_env: string, id: string, _mode: string, method?: string) => {
        calls.push(`start ${id} ${method}`);
        return keyWanted;
      },
      "Client.providerAuthState": { ...keyWanted, phase: "succeeded" },
      "Client.respondProviderAuth": async (_env: string, _id: string, _flow: string, _interaction: string, field: string, value: string) => {
        calls.push(`${field}=${value}`);
        return keyWanted;
      },
    } },
  });
  await app.waitUntil(() => app.accessibility("id:welcome-key")?.label === "Sign in to Claude Code" && app.enabled("id:welcome-key"));
  await app.press("id:welcome-link-apiKey");
  await app.waitFor("id:welcome-auth-input-claude");
  expect(calls).toEqual(["start claude apiKey"]);
  expect(app.openedUrls()).toEqual([]);
  await app.type("id:welcome-auth-input-claude", "sk-ant-secret");
  expect(app.texts().join(" ")).not.toContain("sk-ant-secret");
  await app.press("id:welcome-auth-submit-claude");
  await app.waitUntil(() => calls.includes("apiKey=sk-ant-secret"));
});
