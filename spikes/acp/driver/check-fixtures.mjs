import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const dir = path.resolve(here, "..", "fixtures");
let bad = 0;

for (const file of fs.readdirSync(dir).filter((f) => f.endsWith(".jsonl")).sort()) {
  const frames = fs.readFileSync(path.join(dir, file), "utf8").trim().split("\n").map((l) => JSON.parse(l));
  const problems = [];
  if (frames[0]?.dir !== "c2a" || frames[0]?.msg?.method !== "initialize") problems.push("first frame is not initialize");
  let last = -1;
  const open = { c2a: new Map(), a2c: new Map() };
  for (const [i, f] of frames.entries()) {
    if (!["c2a", "a2c"].includes(f.dir)) problems.push(`frame ${i}: bad dir`);
    if (typeof f.t_ms !== "number" || f.t_ms < last) problems.push(`frame ${i}: t_ms not monotonic`);
    last = f.t_ms;
    const m = f.msg;
    if (m?.jsonrpc !== "2.0") problems.push(`frame ${i}: not JSON-RPC 2.0`);
    if (m.method !== undefined && m.id !== undefined) open[f.dir].set(m.id, m.method);
    if (m.method === undefined) {
      const peer = f.dir === "c2a" ? "a2c" : "c2a";
      if (!open[peer].delete(m.id)) problems.push(`frame ${i}: response to unknown id ${m.id}`);
    }
  }
  for (const [d, pending] of Object.entries(open)) {
    for (const [id, method] of pending) problems.push(`${d} request ${id} (${method}) never answered`);
  }
  const stops = frames.filter((f) => f.msg.result?.stopReason).map((f) => f.msg.result.stopReason);
  console.log(`${problems.length ? "FAIL" : "ok  "} ${file} frames=${frames.length} stop=${stops.join(",") || "-"}${problems.length ? " " + problems.join("; ") : ""}`);
  if (problems.length) bad++;
}
process.exit(bad ? 1 : 0);
