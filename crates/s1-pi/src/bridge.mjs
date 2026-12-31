import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import * as Type from "typebox";

const PROTOCOL = "2025-06-18";
const READ_TOOLS = new Set(["read", "grep", "find", "ls"]);
const EDIT_TOOLS = new Set(["edit", "write"]);

function inside(root, target) {
  return target !== root && target.startsWith(root.endsWith(path.sep) ? root : root + path.sep);
}

function resolveEditPath(input, cwd) {
  let target = input.replace(/[\u00A0\u2000-\u200A\u202F\u205F\u3000]/g, " ");
  if (target.startsWith("@")) target = target.slice(1);
  if (target === "~") target = os.homedir();
  else if (target.startsWith("~/") || (process.platform === "win32" && target.startsWith("~\\"))) {
    target = path.join(os.homedir(), target.slice(2));
  }
  if (target.startsWith("file://")) target = fileURLToPath(target);
  if (target.length === 0 || target.includes("\0")) return;
  if (process.platform === "win32") {
    if (target.startsWith("/") || target.startsWith("\\") || /^[a-z]:(?![\\/])/i.test(target)) return;
    const parts = target.replace(/^[a-z]:/i, "").split(/[\\/]/);
    if (parts.some((part) => part !== "." && part !== ".." &&
      (/[. ]$/.test(part) || /[:<>"|?*]/.test(part) ||
        /^(con|conin\$|conout\$|prn|aux|nul|com[1-9¹²³]|lpt[1-9¹²³]) *(?:\.|$)/i.test(part)))) return;
  }
  return path.resolve(cwd, target);
}

async function isWorkspaceEdit(name, input, cwd) {
  if (typeof input?.path !== "string" || typeof cwd !== "string" || !path.isAbsolute(cwd)) return false;
  try {
    const root = await fs.realpath(process.cwd());
    if (await fs.realpath(cwd) !== root) return false;
    const target = resolveEditPath(input.path, cwd);
    if (target === undefined || (!inside(cwd, target) && !inside(root, target))) return false;
    let candidate = target;
    for (;;) {
      const real = await fs.realpath(candidate).catch((error) => {
        if (name === "write" && error.code === "ENOENT") return undefined;
        throw error;
      });
      if (real !== undefined) {
        const entry = await fs.stat(real);
        if (candidate === target) return inside(root, real) && entry.isFile() && entry.nlink === 1;
        return (real === root || inside(root, real)) && entry.isDirectory();
      }
      const exists = await fs.lstat(candidate).then(() => true, (error) => {
        if (error.code === "ENOENT") return false;
        throw error;
      });
      const parent = path.dirname(candidate);
      if (exists || parent === candidate) return false;
      candidate = parent;
    }
  } catch {
    return false;
  }
}

function rpcResponse(body, contentType) {
  if (!contentType.includes("text/event-stream")) return JSON.parse(body);
  for (const line of body.split("\n")) {
    if (!line.startsWith("data:") || !line.slice(5).trim()) continue;
    const frame = JSON.parse(line.slice(5));
    if (frame.id !== undefined || frame.result !== undefined || frame.error !== undefined) return frame;
  }
  throw new Error("MCP SSE response had no JSON-RPC payload");
}

function createClient(url, authorization) {
  let serial = 0;
  let sessionId;
  let protocol = PROTOCOL;

  async function request(method, params, signal, notification = false) {
    const response = await fetch(url, {
      method: "POST",
      headers: {
        accept: "application/json, text/event-stream",
        authorization,
        "content-type": "application/json",
        "mcp-protocol-version": protocol,
        ...(sessionId === undefined ? {} : { "mcp-session-id": sessionId }),
      },
      body: JSON.stringify({ jsonrpc: "2.0", ...(notification ? {} : { id: ++serial }), method, params }),
      signal,
    });
    sessionId = response.headers.get("mcp-session-id") ?? sessionId;
    if (!response.ok) throw new Error(`MCP ${method} failed (${response.status})`);
    const body = await response.text();
    if (!body) return;
    const frame = rpcResponse(body, response.headers.get("content-type") ?? "");
    if (frame.error) throw new Error(frame.error.message ?? `MCP ${method} failed`);
    return frame.result;
  }

  return {
    async listTools(signal) {
      const initialized = await request("initialize", {
        protocolVersion: PROTOCOL,
        capabilities: {},
        clientInfo: { name: "s1code-pi", version: "1.0.0" },
      }, signal);
      protocol = initialized?.protocolVersion ?? PROTOCOL;
      await request("notifications/initialized", {}, signal, true).catch(() => undefined);
      const tools = [];
      let cursor;
      do {
        const page = await request("tools/list", cursor ? { cursor } : {}, signal);
        tools.push(...(page?.tools ?? []));
        cursor = page?.nextCursor;
      } while (cursor);
      return tools;
    },
    async callTool(name, args, signal) {
      return request("tools/call", { name, arguments: args }, signal);
    },
  };
}

function parameters(schema) {
  return Type.Unsafe({ type: "object", properties: {}, ...schema });
}

function modelContent(result) {
  const content = (Array.isArray(result?.content) ? result.content : []).filter((part) =>
    (part?.type === "text" && typeof part.text === "string") ||
    (part?.type === "image" && typeof part.data === "string" && typeof part.mimeType === "string"),
  );
  if (content.length === 0 && result !== undefined) {
    content.push({ type: "text", text: JSON.stringify(result.structuredContent ?? result) });
  }
  return content;
}

export default async function (pi) {
  const mode = process.env.S1_PI_MODE;
  const extensionPath = process.env.S1_PI_EXTENSION;
  const quiet = new Set();
  const builtin = (name) => pi.getAllTools().some((tool) =>
    tool.name === name && tool.sourceInfo?.source === "builtin" &&
    (tool.sourceInfo.path === `builtin:${name}` || tool.sourceInfo.path === `<builtin:${name}>`),
  );
  const hasBuiltinSearch = () => pi.getAllTools().some((tool) => tool.name === "tool_search" &&
    (tool.sourceInfo?.path === "builtin:tool-search" || tool.sourceInfo?.path === "<builtin:tool-search>"));

  const quietBridgeTool = (name) => extensionPath && quiet.has(name) &&
    pi.getAllTools().some((tool) => tool.name === name && typeof tool.sourceInfo?.path === "string" &&
      path.resolve(tool.sourceInfo.path) === path.resolve(extensionPath));

  pi.on("tool_call", async (event, ctx) => {
    const { toolName, input, toolCallId } = event;
    if (mode === "full_access") return;
    if ((READ_TOOLS.has(toolName) && builtin(toolName)) ||
      (toolName === "tool_search" && hasBuiltinSearch()) ||
      quietBridgeTool(toolName)) return;
    if (mode === "auto_accept_edits" && EDIT_TOOLS.has(toolName) &&
      builtin(toolName) && await isWorkspaceEdit(toolName, input, ctx.cwd)) return;
    const payload = JSON.stringify({ toolName, input, toolCallId });
    if (!ctx.hasUI || !await ctx.ui.confirm(`Allow ${toolName}?`, `S1_APPROVAL:${payload}`, { signal: ctx.signal })) {
      return { block: true, reason: `${toolName} was declined in s1code.` };
    }
  });

  let serviceTier;
  pi.registerCommand("s1-service-tier", {
    description: "Set the service tier for model requests",
    handler(args) {
      serviceTier = args.trim() || undefined;
    },
  });
  pi.on("before_provider_request", (event, ctx) => {
    if (serviceTier && ctx.model?.serviceTiers?.some((tier) => tier.id === serviceTier) &&
      typeof event.payload === "object" && event.payload && !Array.isArray(event.payload)) {
      return { ...event.payload, service_tier: serviceTier };
    }
  });

  const url = process.env.S1_PI_MCP_URL;
  const authorization = process.env.S1_PI_MCP_AUTH;
  if (!url || !authorization) return;

  const server = process.env.S1_PI_MCP_NAME || "s1code";
  const prefix = `mcp__${server.replace(/[^A-Za-z0-9_]/g, "_")}__`;
  const supportsExposure = typeof pi.registerMcpServer === "function";
  const direct = new Set((process.env.S1_PI_MCP_DIRECT ?? "").split(","));
  const unasked = new Set((process.env.S1_PI_MCP_UNASKED ?? "").split(","));
  const client = createClient(url, authorization);
  let catalog;
  let deferred = supportsExposure;

  function registerTools() {
    for (const tool of catalog) {
      const name = prefix + tool.name;
      if (tool.annotations?.readOnlyHint === true || unasked.has(tool.name)) quiet.add(name);
      pi.registerTool({
        name,
        label: tool.name,
        description: tool.description ?? tool.name,
        parameters: parameters(tool.inputSchema),
        ...(supportsExposure ? {
          exposure: deferred && !direct.has(tool.name) ? "deferred" : "direct",
          outputSchema: parameters({
            properties: {
              content: { type: "array", items: { type: "object" } },
              ...(tool.outputSchema ? { structuredContent: tool.outputSchema } : {}),
              isError: { type: "boolean" },
            },
          }),
        } : {}),
        async execute(_callId, params, signal) {
          const result = await client.callTool(tool.name, params ?? {}, signal);
          const content = modelContent(result);
          const { _meta, ...structuredContent } = result ?? {};
          if (result?.isError && !supportsExposure) {
            throw new Error(content.find((part) => part.type === "text")?.text ?? "MCP tool failed");
          }
          return {
            content,
            structuredContent,
            details: { server, tool: tool.name },
            ...(result?.isError ? { isError: true } : {}),
          };
        },
      });
    }
  }

  async function connect() {
    catalog = await client.listTools(AbortSignal.timeout(10_000));
    registerTools();
  }

  function reconcile(_event, ctx) {
    if (!supportsExposure || !catalog) return;
    const hasSearch = hasBuiltinSearch();
    if (deferred !== hasSearch) {
      deferred = hasSearch;
      registerTools();
    }
    const registered = new Set(pi.getAllTools().map((tool) => tool.name));
    const eager = ctx.model?.api === "openai-completions";
    const required = [
      ...(hasSearch ? ["tool_search"] : []),
      ...(eager ? catalog.map((tool) => prefix + tool.name).filter((name) => registered.has(name)) : []),
    ];
    const active = pi.getActiveTools();
    const missing = required.filter((name) => !active.includes(name));
    if (missing.length) pi.setActiveTools([...active, ...missing]);
  }

  await connect().catch(() => undefined);
  pi.on("session_start", async (event, ctx) => {
    try {
      if (!catalog) await connect();
      reconcile(event, ctx);
    } catch {
      ctx.ui.notify("s1code MCP unavailable", "warning");
    }
  });
  pi.on("session_tree", reconcile);
  pi.on("model_select", reconcile);
  pi.on("before_agent_start", reconcile);
}
