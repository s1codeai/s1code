import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const spike = path.resolve(here, "..");
const repo = path.resolve(spike, "..", "..");
const home = os.homedir();
const user = os.userInfo().username;
const rawDir = path.join(spike, ".raw");
const outDir = path.join(spike, "fixtures");

function dashed(p) {
  return p.replace(/[^A-Za-z0-9]/g, "-");
}

function escapeRegex(s) {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function literal(from, to) {
  return [new RegExp(escapeRegex(from), "g"), to];
}

const tmp = os.tmpdir().replace(/\/$/, "");

export const RULES = [
  ...["claude", "codex"].flatMap((agent) => [
    literal(path.join(spike, "sandbox", agent), "/work/sandbox"),
    literal(dashed(path.join(spike, "sandbox", agent)), "-work-sandbox"),
  ]),
  [new RegExp(escapeRegex(path.join(spike, ".raw")) + "/[A-Za-z0-9_.-]+\\.probe\\.log", "g"), "/work/logs/probe.log"],
  literal(path.join(spike, "mcp-probe", "target", "release", "s1-mcp-probe"), "/work/bin/s1-mcp-probe"),
  literal(spike, "/work/spike"),
  literal(repo, "/work/repo"),
  literal(dashed(repo), "-work-repo"),
  literal(path.join("/private", tmp), "/tmp/agent"),
  literal(tmp, "/tmp/agent"),
  literal(home, "/home/user"),
  literal(dashed(home), "-home-user"),
  [/s1tok_spike_7f3a9c/g, "s1tok_fixture"],
  [/[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}/g, "user@example.com"],
  [/a1deMac-mini(\.local)?/g, "host"],
  [/a1的Mac mini/g, "host"],
  [new RegExp(`(["'/ ])${escapeRegex(user)}(["'/ ])`, "g"), "$1user$2"],
];

export function redactText(text) {
  let out = text;
  for (const [re, to] of RULES) {
    out = out.replace(re, to);
  }
  return out;
}

export const FIXTURES = {
  claude: ["discover", "init-v2", "read-search", "edit-create", "execute", "execute-termmeta", "execute-allow-always", "delete-reject", "plan", "plan-mode", "mcp", "mode-default", "mode-accept-edits", "mode-full-access", "load", "cancel-streaming", "cancel-permission"],
  codex: ["discover", "init-v2", "read-search", "edit-create", "edit-patch", "patch-create-delete", "execute", "execute-termmeta", "delete-reject", "plan", "plan-mode", "think", "mcp", "mode-default", "mode-accept-edits", "mode-full-access", "load", "cancel-streaming", "cancel-permission"],
};

const FORBIDDEN = [home, "/Users/", "/private/var/", "/var/folders/", "a1deMac", "a1的", "s1tok_spike"];

function redactFile(src, dest) {
  const lines = fs.readFileSync(src, "utf8").split("\n").filter(Boolean);
  const out = [];
  for (const line of lines) {
    const red = redactText(line);
    JSON.parse(red);
    out.push(red);
  }
  const body = out.join("\n") + "\n";
  const leaks = FORBIDDEN.filter((f) => body.includes(f));
  const emails = body.match(/[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}/g)?.filter((e) => e !== "user@example.com") ?? [];
  fs.writeFileSync(dest, body);
  return { lines: out.length, leaks, emails: [...new Set(emails)] };
}

if (process.argv[1] && import.meta.url.endsWith(process.argv[1].split("/").pop())) {
  fs.mkdirSync(outDir, { recursive: true });
  const names = process.argv.slice(2);
  const list = names.length ? names : Object.entries(FIXTURES).flatMap(([agent, scenarios]) => scenarios.map((s) => `${agent}-${s}`));
  const files = list.map((n) => `${n}.jsonl`);
  for (const f of files) {
    const report = redactFile(path.join(rawDir, f), path.join(outDir, f));
    console.log(f, JSON.stringify(report));
  }
}
