import { expect, test } from "nsh/test";
import type { PullRequestFocus, PullRequestView, ThreadView } from "../../store/types";
import type { CrewMember, CrewState } from "../workbench/crew";
import { chatGroup, chatRows, staysListed } from "./groups";

const chat = (state: CrewState, thread: Partial<ThreadView> = {}) => ({ state, thread: { archived: false, done: false, awaitingSlot: false, pullRequests: [], ...thread } as unknown as ThreadView });
const pull = (focus: PullRequestFocus, more: Partial<PullRequestView> = {}) => ({ pullRequests: [{ state: "open", isDraft: false, focus, ...more }] as PullRequestView[] });

test("a chat goes by what it needs next", () => {
  expect(chatGroup(chat("waiting"))).toBe("waiting");
  expect(chatGroup(chat("failed"))).toBe("waiting");
  expect(chatGroup(chat("running"))).toBe("running");
  expect(chatGroup(chat("done"))).toBe("idle");
  expect(chatGroup(chat("running", { awaitingSlot: true }))).toBe("queued");
  expect(chatGroup(chat("failed", { done: true }))).toBe("done");
});

test("an idle chat goes by its open pull request", () => {
  expect(chatGroup(chat("done", pull("ready")))).toBe("ready");
  expect(chatGroup(chat("done", pull("failing")))).toBe("waiting");
  expect(chatGroup(chat("done", pull("failing", { repairs: 1, checksState: "failing" })))).toBe("running");
  expect(chatGroup(chat("done", pull("pending")))).toBe("running");
  expect(chatGroup(chat("done", pull("ready", { isDraft: true })))).toBe("idle");
  expect(chatGroup(chat("done", pull("ready", { state: "merged" })))).toBe("idle");
  expect(chatGroup(chat("running", pull("ready")))).toBe("running");
});

test("only chats with something left to do stay in the sidebar", () => {
  expect(staysListed(chat("done").thread, "done")).toBe(false);
  expect(staysListed(chat("done", pull("ready")).thread, "done")).toBe(true);
});

test("open chats list what waits for the user first", () => {
  const member = (threadId: string, state: CrewState, thread: Partial<ThreadView> = {}) => chat(state, { threadId, updatedAt: 1, ...thread }) as unknown as CrewMember;
  const members = [member("idle", "done"), member("run", "running"), member("old", "waiting"), member("new", "waiting", { updatedAt: 9 }), member("gone", "done", { done: true })];
  expect(chatRows(members, "open").map((row) => row.member.thread.threadId)).toEqual(["new", "old", "run", "idle"]);
  expect(chatRows(members, "done").map((row) => row.member.thread.threadId)).toEqual(["gone"]);
});
