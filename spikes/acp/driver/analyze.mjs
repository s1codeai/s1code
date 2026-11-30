import fs from "node:fs";

function load(file) {
  return fs
    .readFileSync(file, "utf8")
    .trim()
    .split("\n")
    .filter(Boolean)
    .map((l) => JSON.parse(l));
}

function contentShape(content) {
  if (!Array.isArray(content)) return null;
  return content.map((c) => {
    if (c.type === "content") return `content:${c.content?.type}`;
    if (c.type === "diff") return `diff(${c.oldText == null ? "new" : "old"})`;
    return c.type;
  });
}

function short(value, n = 160) {
  if (value === undefined) return undefined;
  const s = typeof value === "string" ? value : JSON.stringify(value);
  return s.length > n ? s.slice(0, n) + "…" : s;
}

export function analyze(file) {
  const frames = load(file);
  const methods = { c2a: {}, a2c: {} };
  const updates = {};
  const tools = new Map();
  const permissions = [];
  const terminals = [];
  const responses = {};
  const idToMethod = { c2a: new Map(), a2c: new Map() };
  const extNotifications = {};
  for (const { dir, msg } of frames) {
    if (msg.method) {
      methods[dir][msg.method] = (methods[dir][msg.method] ?? 0) + 1;
      if (msg.id !== undefined) idToMethod[dir].set(msg.id, msg.method);
    } else {
      const other = dir === "c2a" ? "a2c" : "c2a";
      const m = idToMethod[other].get(msg.id);
      if (m) responses[m] = msg.error ? { error: msg.error } : { ok: true, result: short(msg.result, 300) };
    }
    if (dir === "a2c" && msg.method && msg.method !== "session/update" && msg.id === undefined) {
      extNotifications[msg.method] = (extNotifications[msg.method] ?? 0) + 1;
    }
    if (msg.method === "session/update") {
      const u = msg.params.update;
      updates[u.sessionUpdate] = (updates[u.sessionUpdate] ?? 0) + 1;
      if (u.sessionUpdate === "tool_call" || u.sessionUpdate === "tool_call_update") {
        const t = tools.get(u.toolCallId) ?? { toolCallId: u.toolCallId, events: [] };
        t.events.push({
          type: u.sessionUpdate,
          status: u.status,
          kind: u.kind,
          title: short(u.title, 100),
          name: u.name,
          locations: u.locations,
          content: contentShape(u.content),
          rawInput: u.rawInput === undefined ? undefined : short(u.rawInput, 240),
          rawOutput: u.rawOutput === undefined ? undefined : short(u.rawOutput, 120),
          meta: u._meta ? Object.keys(u._meta) : undefined,
        });
        tools.set(u.toolCallId, t);
      }
    }
    if (msg.method === "session/request_permission") {
      permissions.push({
        toolCall: {
          toolCallId: msg.params.toolCall?.toolCallId,
          kind: msg.params.toolCall?.kind,
          title: short(msg.params.toolCall?.title, 100),
          rawInput: short(msg.params.toolCall?.rawInput, 200),
          keys: Object.keys(msg.params.toolCall ?? {}),
        },
        options: msg.params.options,
      });
    }
    if (msg.method?.startsWith("terminal/")) {
      terminals.push({ method: msg.method, params: short(msg.params, 200) });
    }
  }
  return { frames: frames.length, methods, responses, extNotifications, updates, permissions, terminals, tools: [...tools.values()] };
}

if (process.argv[1] && import.meta.url.endsWith(process.argv[1].split("/").pop())) {
  for (const file of process.argv.slice(2)) {
    console.log(`##### ${file}`);
    console.log(JSON.stringify(analyze(file), null, 1));
  }
}
