import { expect, test } from "nsh/test";
import type { AgentKind, AgentView } from "../../../store/types";
import { accountInitials, accountName, accountTitle, agentGroups, freeName, repeatedAccount } from "./accounts";
import { runtimeFor, suggestedId, type Draft } from "./draft";
import { emptyRuntime } from "./runtime";

type Sign = { email?: string; plan?: string; signedOut?: boolean };

function agent(agentId: string, kind: AgentKind, name: string, sign: Sign = {}): AgentView {
  return {
    agentId, kind, name, enabled: true, available: true,
    health: { installed: true, state: "ready", authStatus: sign.signedOut ? "unauthenticated" : "authenticated", authType: sign.plan ?? "", authLabel: sign.plan ?? "", email: sign.email ?? "" },
  } as AgentView;
}

const work = agent("claude_work", "claude", "Work", { email: "me@work.example", plan: "Claude Team" });
const personal = agent("claude", "claude", "Claude Code", { email: "me@example.com", plan: "Claude Max" });
const codex = agent("codex", "codex", "Codex");

test("accounts of one agent share a card and custom commands never merge", () => {
  const groups = agentGroups([personal, codex, work, agent("acp_one", "acp", "One"), agent("acp_two", "acp", "Two")]);
  expect(groups.map((group) => [group.name, group.accounts.length])).toEqual([["Claude Code", 2], ["Codex", 1], ["One", 1], ["Two", 1]]);
});

test("only agents with several accounts get an initial and it ignores the agent's own name", () => {
  const initials = accountInitials([agent("claude", "claude", "Claude Code Home"), work, codex]);
  expect([...initials]).toEqual([["claude", "H"], ["claude_work", "W"]]);
});

test("an account still named after its agent keeps the plain logo and reads as the default", () => {
  expect([...accountInitials([personal, work])]).toEqual([["claude_work", "W"]]);
  expect([personal, work].map(accountTitle)).toEqual(["Default", "Work"]);
});

test("an account name carries its agent unless it already does", () => {
  expect(accountName(work)).toBe("Claude Code · Work");
  expect(accountName(personal)).toBe("Claude Code");
  expect(accountName(agent("acp_one", "acp", "One"))).toBe("One");
});

test("signing in twice with one plan is spotted while another plan or a signed-out account is not", () => {
  const again = agent("claude_2", "claude", "Claude Code 2", { email: "me@example.com", plan: "Claude Max" });
  const other = agent("claude_3", "claude", "Claude Code 3", { email: "me@example.com", plan: "Claude Team" });
  const out = agent("claude_4", "claude", "Claude Code 4", { email: "me@example.com", plan: "Claude Max", signedOut: true });
  expect(repeatedAccount(again, [personal, work, again])?.agentId).toBe("claude");
  expect(repeatedAccount(other, [personal, work, other])).toBeUndefined();
  expect(repeatedAccount(out, [personal, work, out])).toBeUndefined();
});

test("names and ids step past the ones in use", () => {
  expect(freeName("Claude Max", new Set())).toBe("Claude Max");
  expect(freeName("Claude Max", new Set(["Claude Max", "Claude Max 2"]))).toBe("Claude Max 3");
  const taken = new Set(["claude", "claude_2"]);
  expect(suggestedId("claude", "Claude Code", (id) => taken.has(id))).toBe("claude_3");
  expect(suggestedId("claude", "Work laptop", (id) => taken.has(id))).toBe("claude_work_laptop");
});

test("a separate account keeps its sign-in in its own folder and Codex still shares its sessions", () => {
  const draft: Draft = { name: "", separate: true, runtime: { ...emptyRuntime, homeDir: "~/shared" }, env: [] };
  expect(runtimeFor("claude_work", "claude", draft).homeDir).toBe("~/.claude-s1/claude_work");
  const shared = runtimeFor("codex_work", "codex", draft);
  expect([shared.homeDir, shared.shadowHomePath]).toEqual(["~/shared", "~/.codex-s1/codex_work"]);
  expect(runtimeFor("claude_work", "claude", { ...draft, separate: false }).homeDir).toBe("~/shared");
});
