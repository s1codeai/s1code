import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { AcpClient } from "./acp-client.mjs";
import { SCENARIOS } from "./scenarios.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const spike = path.resolve(here, "..");
const rawDir = path.join(spike, ".raw");
const probe = path.join(spike, "mcp-probe", "target", "release", "s1-mcp-probe");
const token = "s1tok_spike_7f3a9c";

const AGENTS = {
  claude: {
    command: path.join(spike, "node_modules", ".bin", "claude-agent-acp"),
    args: [],
    env: {},
    sessionMeta: { claudeCode: { options: { settingSources: [] } } },
    promptSuffix: "",
  },
  codex: {
    command: path.join(spike, "node_modules", ".bin", "codex-acp"),
    args: [],
    env: { NO_BROWSER: "1" },
    isolatedEnv: { CODEX_CONFIG: JSON.stringify({ features: { codex_hooks: false } }) },
    sessionMeta: null,
    promptSuffix: " Run plain shell commands; do not use the rtk wrapper.",
  },
};

function parseArgs(argv) {
  const out = { protocol: 1, termMeta: false, keepSandbox: false, userSettings: false, env: {} };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--agent") out.agent = argv[++i];
    else if (a === "--scenario") out.scenario = argv[++i];
    else if (a === "--tag") out.tag = argv[++i];
    else if (a === "--protocol") out.protocol = Number(argv[++i]);
    else if (a === "--term-meta") out.termMeta = true;
    else if (a === "--keep-sandbox") out.keepSandbox = true;
    else if (a === "--user-settings") out.userSettings = true;
    else if (a === "--env") {
      const [k, ...v] = argv[++i].split("=");
      out.env[k] = v.join("=");
    }
    else throw new Error(`unknown arg ${a}`);
  }
  return out;
}

const opts = parseArgs(process.argv.slice(2));
const sandbox = path.join(spike, "sandbox", opts.agent ?? "none");
const agent = AGENTS[opts.agent];
const scenario = SCENARIOS[opts.scenario];
if (!agent || !scenario) {
  console.error(`usage: run.mjs --agent <${Object.keys(AGENTS).join("|")}> --scenario <${Object.keys(SCENARIOS).join("|")}>`);
  process.exit(2);
}

fs.mkdirSync(rawDir, { recursive: true });
const name = `${opts.agent}-${opts.tag ?? opts.scenario}`;
const recordPath = path.join(rawDir, `${name}.jsonl`);
const stderrPath = path.join(rawDir, `${name}.stderr.log`);
const eventsPath = path.join(rawDir, `${name}.events.json`);
const probeLog = path.join(rawDir, `${name}.probe.log`);
for (const p of [recordPath, probeLog]) fs.rmSync(p, { force: true });

if (!opts.keepSandbox && !scenario.keepSandbox) {
  execFileSync(path.join(here, "reset-sandbox.sh"), [sandbox]);
}

const client = new AcpClient({
  command: agent.command,
  args: agent.args,
  env: { ...(opts.userSettings ? agent.env : { ...agent.env, ...(agent.isolatedEnv ?? {}) }), ...opts.env },
  cwd: sandbox,
  recordPath,
  stderrPath,
});

const ctx = {
  agentId: opts.agent,
  client,
  sandbox,
  rawDir,
  sessionId: null,
  initResult: null,
  sessionResult: null,
  updates: [],
  permissionPolicy: "allow_once",
  permissionLog: [],
  heldPermissions: [],
  log: (...a) => console.log(`[${name}]`, ...a),
  mcpServers() {
    return [
      {
        name: "s1",
        command: probe,
        args: ["--thread", "spike"],
        env: [
          { name: "S1_BRIDGE_TOKEN", value: token },
          { name: "S1_PROBE_LOG", value: probeLog },
        ],
      },
    ];
  },
  async initialize() {
    const clientCapabilities = {
      fs: { readTextFile: false, writeTextFile: false },
      terminal: true,
    };
    if (opts.termMeta) clientCapabilities._meta = { terminal_output: true };
    const params =
      opts.protocol === 2
        ? {
            protocolVersion: 2,
            info: { name: "s1code-spike", title: "s1code spike driver", version: "0.0.1" },
            capabilities: {},
          }
        : {
            protocolVersion: opts.protocol,
            clientCapabilities,
            clientInfo: { name: "s1code-spike", title: "s1code spike driver", version: "0.0.1" },
          };
    this.initResult = await client.request("initialize", params);
    return this.initResult;
  },
  meta() {
    return !opts.userSettings && agent.sessionMeta ? { _meta: agent.sessionMeta } : {};
  },
  async newSession(extra = {}) {
    this.sessionResult = await client.request("session/new", {
      cwd: sandbox,
      mcpServers: this.mcpServers(),
      ...this.meta(),
      ...extra,
    });
    this.sessionId = this.sessionResult.sessionId;
    fs.writeFileSync(path.join(rawDir, `${name}.session`), this.sessionId);
    return this.sessionResult;
  },
  async loadSession(sessionId) {
    this.sessionId = sessionId;
    this.sessionResult = await client.request("session/load", {
      sessionId,
      cwd: sandbox,
      mcpServers: this.mcpServers(),
      ...this.meta(),
    });
    return this.sessionResult;
  },
  async setMode(modeId) {
    return await client.request("session/set_mode", { sessionId: this.sessionId, modeId });
  },
  async setConfig(configId, value) {
    return await client.request("session/set_config_option", { sessionId: this.sessionId, configId, value });
  },
  async prompt(text) {
    const result = await client.request("session/prompt", {
      sessionId: this.sessionId,
      prompt: [{ type: "text", text: opts.userSettings ? text : text + agent.promptSuffix }],
    });
    this.log("stopReason", result?.stopReason);
    return result;
  },
  cancel() {
    client.notify("session/cancel", { sessionId: this.sessionId });
    for (const held of this.heldPermissions.splice(0)) {
      held({ outcome: { outcome: "cancelled" } });
    }
  },
  sleep(ms) {
    return new Promise((r) => setTimeout(r, ms));
  },
  readSession(otherName) {
    return fs.readFileSync(path.join(rawDir, `${opts.agent}-${otherName}.session`), "utf8").trim();
  },
};

client.onNotification((msg) => {
  if (msg.method === "session/update") {
    ctx.updates.push(msg.params?.update);
  }
});

function pickOption(options, kinds) {
  for (const kind of kinds) {
    const found = options.find((o) => o.kind === kind);
    if (found) return found;
  }
  return null;
}

client.handle("session/request_permission", (params) => {
  const policy = typeof ctx.permissionPolicy === "function" ? ctx.permissionPolicy(params) : ctx.permissionPolicy;
  const entry = {
    toolCallId: params.toolCall?.toolCallId,
    title: params.toolCall?.title,
    kind: params.toolCall?.kind,
    options: params.options,
    policy,
  };
  ctx.permissionLog.push(entry);
  ctx.log("permission", JSON.stringify({ title: entry.title, kind: entry.kind, policy, options: params.options.map((o) => `${o.optionId}:${o.kind}`) }));
  if (policy === "hold") {
    return new Promise((resolve) => ctx.heldPermissions.push(resolve));
  }
  if (policy === "cancelled") {
    return { outcome: { outcome: "cancelled" } };
  }
  const order = {
    allow_once: ["allow_once", "allow_always"],
    allow_always: ["allow_always", "allow_once"],
    reject_once: ["reject_once", "reject_always"],
    reject_always: ["reject_always", "reject_once"],
  }[policy];
  const option = pickOption(params.options, order);
  entry.chosen = option?.optionId ?? null;
  if (!option) return { outcome: { outcome: "cancelled" } };
  return { outcome: { outcome: "selected", optionId: option.optionId } };
});

client.handle("fs/read_text_file", () => {
  const err = new Error("fs capability not advertised");
  err.code = -32601;
  throw err;
});
client.handle("fs/write_text_file", () => {
  const err = new Error("fs capability not advertised");
  err.code = -32601;
  throw err;
});

const timeoutMs = scenario.timeoutMs ?? 240000;
let failure = null;
client.start();
const timer = setTimeout(() => {
  failure = `timeout after ${timeoutMs}ms`;
  ctx.log(failure);
  client.child.kill("SIGTERM");
}, timeoutMs);

try {
  await scenario.run(ctx);
  await ctx.sleep(scenario.tailMs ?? 1500);
} catch (err) {
  failure = failure ?? String(err.message ?? err);
  ctx.log("error", failure);
}
clearTimeout(timer);
await client.stop();

fs.writeFileSync(
  eventsPath,
  JSON.stringify(
    {
      agent: opts.agent,
      scenario: opts.scenario,
      tag: opts.tag ?? null,
      protocol: opts.protocol,
      termMeta: opts.termMeta,
      userSettings: opts.userSettings,
      extraEnv: Object.keys(opts.env),
      failure,
      sessionId: ctx.sessionId,
      permissions: ctx.permissionLog,
      clientEvents: client.events,
      sandboxStatus: safeGitStatus(),
    },
    null,
    2,
  ),
);
ctx.log(failure ? `FAILED: ${failure}` : "done", recordPath);

function safeGitStatus() {
  try {
    return execFileSync("git", ["status", "--porcelain"], { cwd: sandbox, encoding: "utf8" });
  } catch (err) {
    return String(err);
  }
}
