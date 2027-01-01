import assert from "node:assert/strict";
import { createInterface } from "node:readline";

if (process.argv.includes("--version")) {
  console.log("1.0.0");
  process.exit(0);
}

async function projects(server) {
  assert.ok(server?.type === "http");
  assert.match(server.url, /^http:\/\/127\.0\.0\.1:\d+\/mcp$/);
  const headers = new Headers(server.headers.map(({ name, value }) => [name, value]));
  headers.set("Content-Type", "application/json");
  headers.set("Accept", "application/json, text/event-stream");
  headers.set("MCP-Protocol-Version", "2025-06-18");
  const rpc = async (method, params) => {
    const reply = await fetch(server.url, {
      method: "POST", headers, redirect: "error", signal: AbortSignal.timeout(10000),
      body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
    });
    assert.equal(reply.status, 200);
    const text = await reply.text();
    const data = text.split("\n").filter(line => line.startsWith("data:")).map(line => JSON.parse(line.slice(5)));
    const response = data.length ? data.find(message => message.id === 1) : JSON.parse(text);
    assert.ok(response.result && !response.result.isError);
    return response.result;
  };
  const names = (await rpc("tools/list", {})).tools.map(tool => tool.name);
  const call = async (name, args = {}) => {
    const request = { name, arguments: args };
    if (!names.includes(name)) {
      const found = await rpc("tools/call", { name: "tool_search", arguments: { query: name } });
      assert.ok(JSON.stringify(found).includes(name));
    }
    const params = names.includes("tool_call") && !names.includes(name)
      ? { name: "tool_call", arguments: request }
      : request;
    return (await rpc("tools/call", params)).structuredContent;
  };
  const { links } = await call("s1_environment_links");
  const titles = [];
  for (const { environmentId } of links) {
    const { projects } = await call("s1_workspace_list", { environmentId });
    titles.push(...projects.map(project => project.title));
  }
  return JSON.stringify(titles);
}

const send = message => console.log(JSON.stringify({ jsonrpc: "2.0", ...message }));
const sessionId = "access-test";
let server;
for await (const line of createInterface({ input: process.stdin })) {
  const { id, method, params } = JSON.parse(line);
  if (id == null) continue;
  let result = {};
  if (method === "initialize") {
    result = {
      protocolVersion: 1, agentInfo: { name: "Access fixture", version: "1.0.0" },
      agentCapabilities: { mcpCapabilities: { http: true } }, authMethods: [],
    };
  } else if (method === "session/new") {
    server = params.mcpServers?.find(item => item.name === "s1code");
    result = { sessionId };
  } else if (method === "session/prompt") {
    const text = "Visible remote projects " + await projects(server);
    const update = { sessionUpdate: "agent_message_chunk", content: { type: "text", text } };
    send({ method: "session/update", params: { sessionId, update } });
    result = { stopReason: "end_turn" };
  }
  send({ id, result });
}
