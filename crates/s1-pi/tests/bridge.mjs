import assert from "node:assert/strict";
import { mkdtemp, writeFile, symlink, rm, mkdir, link } from "node:fs/promises";
import { registerHooks } from "node:module";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

registerHooks({
  resolve(specifier, context, next) {
    if (specifier === "typebox") {
      return { url: "data:text/javascript,export const Unsafe = schema => schema", shortCircuit: true };
    }
    return next(specifier, context);
  },
});

const source = new URL("../src/bridge.mjs", import.meta.url);
const { default: extension } = await import(source);
const workspace = await mkdtemp(path.join(tmpdir(), "s1-pi-extension-"));
const originalCwd = process.cwd();

try {
  process.chdir(workspace);
  await writeFile("file", "hello");
  await link("file", "hardlink");
  await symlink(tmpdir(), "escape");
  await symlink("missing", "dangling");
  await mkdir("nested");

  process.env.S1_PI_EXTENSION = fileURLToPath(source);
  process.env.S1_PI_MODE = "auto_accept_edits";
  process.env.S1_PI_MCP_URL = "http://localhost/mcp";
  process.env.S1_PI_MCP_AUTH = "Bearer fake-token";
  process.env.S1_PI_MCP_NAME = "s1code";
  process.env.S1_PI_MCP_DIRECT = "lookup";
  process.env.S1_PI_MCP_UNASKED = "note";

  for (const supportsExposure of [false, true]) {
    const events = new Map();
    const tools = new Map();
    const requests = [];
    const confirms = [];
    let active = [];
    globalThis.fetch = async (_, options) => {
      const request = JSON.parse(options.body);
      requests.push(request.method);
      assert.equal(options.headers.authorization, "Bearer fake-token");
      assert.equal(options.headers["mcp-protocol-version"], "2025-06-18");
      if (request.method === "initialize") {
        return new Response(JSON.stringify({ id: request.id, result: {} }), {
          headers: { "mcp-session-id": "fixture-session" },
        });
      }
      assert.equal(options.headers["mcp-session-id"], "fixture-session");
      if (request.method === "tools/list" && !request.params.cursor) {
        const result = {
          tools: [{ name: "lookup", annotations: { readOnlyHint: true } }],
          nextCursor: "page-2",
        };
        return new Response(`data: ${JSON.stringify({ id: request.id, result })}\n\n`, {
          headers: { "content-type": "text/event-stream" },
        });
      }
      const result = request.method === "tools/list"
        ? { tools: [{ name: "change" }, { name: "note" }] }
        : { content: [{ type: "text", text: "done" }] };
      return new Response(JSON.stringify({ id: request.id, result }));
    };

    const pi = {
      on(name, handler) { events.set(name, handler); },
      getAllTools() { return [...tools.values()]; },
      getActiveTools() { return active; },
      setActiveTools(names) { active = names; },
      registerTool(tool) {
        tools.set(tool.name, { ...tool, sourceInfo: { path: fileURLToPath(source) } });
      },
      registerCommand() {},
      ...(supportsExposure ? {
        registerMcpServer() { assert.fail("The extension owns the HTTP client"); },
      } : {}),
    };
    for (const name of ["read", "write", "edit", "bash"]) {
      tools.set(name, { name, sourceInfo: { source: "builtin", path: `<builtin:${name}>` } });
    }
    if (supportsExposure) {
      tools.set("tool_search", { name: "tool_search", sourceInfo: { path: "<builtin:tool-search>" } });
    }

    await extension(pi);
    assert.deepEqual(requests, ["initialize", "notifications/initialized", "tools/list", "tools/list"]);
    const lookup = tools.get("mcp__s1code__lookup");
    const change = tools.get("mcp__s1code__change");
    assert.equal(lookup.exposure, supportsExposure ? "direct" : undefined);
    assert.equal(change.exposure, supportsExposure ? "deferred" : undefined);
    if (supportsExposure) {
      await events.get("before_agent_start")({}, { model: { api: "anthropic-messages" } });
      assert.deepEqual(active, ["tool_search"]);
      await events.get("session_start")({}, { model: { api: "openai-completions" } });
      assert.deepEqual(active, ["tool_search", lookup.name, change.name, "mcp__s1code__note"]);
    }

    const call = (toolName, input) => events.get("tool_call")(
      { toolCallId: "t1", toolName, input },
      {
        cwd: process.cwd(),
        hasUI: true,
        ui: { confirm(...args) { confirms.push(args); return false; } },
      },
    );
    assert.equal(await call("read", { path: "file" }), undefined);
    assert.equal(await call("write", { path: "@nested/new" }), undefined);
    assert.equal(await call(lookup.name, {}), undefined);
    assert.equal(await call("mcp__s1code__note", {}), undefined);
    assert.equal((await call("write", { path: "escape/new" })).block, true);
    assert.equal((await call("write", { path: "dangling" })).block, true);
    assert.equal((await call("edit", { path: "hardlink" })).block, true);
    assert.equal((await call("bash", { command: "cat file" })).block, true);
    assert.equal((await call(change.name, {})).block, true);
    tools.get("read").sourceInfo = { path: "other-extension" };
    assert.equal((await call("read", { path: "file" })).block, true);
    lookup.sourceInfo = { path: "other-extension" };
    assert.equal((await call(lookup.name, {})).block, true);
    assert.match(confirms[0][1], /^S1_APPROVAL:/);
    assert.equal((await lookup.execute("t2", {})).content[0].text, "done");
  }
} finally {
  process.chdir(originalCwd);
  await rm(workspace, { recursive: true, force: true });
}
