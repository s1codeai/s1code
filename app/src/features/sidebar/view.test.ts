import { signal } from "nsh";
import { threadRows } from "./SectionHeader";
import { expect, test } from "nsh/test";
import { setLocale } from "nsh/i18n";
import type { ThreadView } from "../../store/types";
import { childrenByParent, doneThreads, EXPAND_ALL_WITHIN, familyState, listed, PROJECT_PAGE_COUNT, PROJECT_PREVIEW_COUNT, previewThreads, resetFilters, rowsShown, rowState, rowStates, setSidebarView, sidebarNow, sortThreads, threadAge, toggleFolded } from "./view";

function thread(extra: Partial<ThreadView>): ThreadView {
  return {
    envId: "local",
    threadId: `t-${Math.random()}`,
    title: "",
    status: "completed",
    busy: false,
    backgroundWaiting: false,
    background: [],
    createdAt: 0,
    updatedAt: 0,
    archived: false,
    done: false,
    ...extra,
  } as ThreadView;
}

test("held background work shows the waiting state", () => {
  expect(rowState(thread({ backgroundWaiting: true }))).toBe("waiting");
  expect(rowState(thread({ status: "cancelled", backgroundWaiting: true }))).toBe("waiting");
});

test("live states and errors outrank waiting", () => {
  expect(rowState(thread({ status: "running", busy: true, backgroundWaiting: true }))).toBe("working");
  expect(rowState(thread({ status: "failed", backgroundWaiting: true }))).toBe("error");
  expect(rowState(thread({ status: "waitingApproval", backgroundWaiting: true }))).toBe("attention");
});

test("a wait only the user can end asks for attention ahead of waiting and errors", () => {
  expect(rowState(thread({ backgroundWaiting: true, waitingOnUser: true }))).toBe("attention");
  expect(rowState(thread({ status: "failed", backgroundWaiting: true, waitingOnUser: true }))).toBe("attention");
  expect(rowState(thread({ backgroundWaiting: true, waitingOnUser: false }))).toBe("waiting");
});

test("background work that does not hold leaves the row done", () => {
  expect(rowState(thread({ background: [{ taskId: "s", kind: "command", holds: false }] as ThreadView["background"] }))).toBe("done");
});

test("the status filter lists every state in the order a row picks between them", () => {
  expect(rowStates).toEqual(["attention", "working", "error", "waiting", "unread", "draft", "done"]);
});

test("a folded parent surfaces approvals and running work, never a failed subagent", () => {
  const child = (status: ThreadView["status"]) => thread({ status, parentThreadId: "p" });
  expect(familyState("working", [child("failed")])).toBe("working");
  expect(familyState("done", [child("failed"), child("interrupted")])).toBe("done");
  expect(familyState("unread", [child("running"), child("failed")])).toBe("working");
  expect(familyState("working", [child("running"), child("waitingApproval")])).toBe("attention");
  expect(familyState("error", [])).toBe("error");
});

test("the default list skips state lookups and excludes pinned and done threads", () => {
  let reads = 0;
  const visible: ThreadView = {
    ...thread({}),
    get status() {
      reads++;
      return "completed" as const;
    },
  };
  const archived = thread({ archived: true, status: "failed" });
  const finished = thread({ done: true, status: "failed" });
  const rows = [visible, archived, finished, thread({ pinned: true })];
  const result = listed(rows);
  expect(reads).toBe(0);
  expect(result).toEqual([visible]);
  try {
    setSidebarView({ hidden: ["done"] });
    expect(listed(rows)).toEqual([]);
  } finally {
    resetFilters();
  }
  expect(listed(rows)).toEqual([visible]);
});

test("done chats list newest first, keep their subagents nested and never show as unread", () => {
  const older = thread({ threadId: "older", done: true, updatedAt: 1 });
  const newer = thread({ threadId: "newer", done: true, updatedAt: 2 });
  const child = thread({ threadId: "child", updatedAt: 3, parentThreadId: "newer" });
  const grandchild = thread({ threadId: "grandchild", done: true, updatedAt: 5, parentThreadId: "child" });
  const orphan = thread({ threadId: "orphan", done: true, updatedAt: 0, parentThreadId: "open" });
  const side = thread({ threadId: "side", done: true, updatedAt: 4, creationSource: "sideChat" });
  const open = thread({ threadId: "open" });
  const done = doneThreads([older, open, child, side, orphan, newer, grandchild]);
  expect(done.roots).toEqual([newer, older, orphan]);
  expect(done.kin).toEqual([child, grandchild]);
  const shelved = thread({ threadId: "shelved", archived: true, archivedAt: 5, updatedAt: 9 });
  const legacy = thread({ threadId: "legacy", archived: true, updatedAt: 7 });
  const under = thread({ threadId: "under", archived: true, parentThreadId: "shelved" });
  const split = doneThreads([shelved, newer, under, legacy]);
  expect([split.roots, split.archived, split.kin]).toEqual([[newer], [legacy, shelved], [under]]);
  const later = Date.now() + 60_000;
  expect(rowState(thread({ updatedAt: later }))).toBe("unread");
  expect(rowState(thread({ archived: true, updatedAt: later }))).toBe("done");
  expect(rowState(thread({ done: true, updatedAt: later }))).toBe("done");
});

const list = (count: number) => Array.from({ length: count }, (_, index) => thread({ threadId: `t${index}` }));
const none = () => undefined;

test("a project folds by the rows it shows, not by the subagents behind them", () => {
  const roots = list(3);
  const crew = Array.from({ length: 60 }, (_, index) => thread({ threadId: `s${index}`, parentThreadId: index < 50 ? "gone" : "t0" }));
  const families = () => childrenByParent([...roots, ...crew]);
  expect(rowsShown(roots, families)).toBe(3);
  toggleFolded(roots[0]!);
  try {
    expect(rowsShown(roots, families)).toBe(13);
  } finally {
    toggleFolded(roots[0]!);
  }
});

test("streaming and completion do not move a chat ahead of a newer user message", () => {
  const older = thread({ threadId: "a", createdAt: 1, updatedAt: 3, status: "running" });
  const newer = thread({ threadId: "b", createdAt: 2, latestUserMessageAt: 3, updatedAt: 4, status: "running" });
  const streaming = { ...older, updatedAt: 5 };
  const done = { ...streaming, updatedAt: 6, status: "completed" as const };
  expect(sortThreads([older, newer])).toEqual([newer, older]);
  expect(sortThreads([streaming, newer])).toEqual([newer, streaming]);
  expect(sortThreads([done, newer])).toEqual([newer, done]);
  const followUp = { ...done, latestUserMessageAt: 7, updatedAt: 7 };
  const reply = { ...newer, updatedAt: 8 };
  expect(sortThreads([reply, followUp])).toEqual([followUp, reply]);
  try {
    setSidebarView({ ordering: "created" });
    expect(sortThreads([followUp, reply])).toEqual([reply, followUp]);
  } finally {
    setSidebarView({ ordering: "updated" });
  }
});

test("sidebar age follows the selected time even when a chat is pinned or streaming", () => {
  const now = sidebarNow();
  const chat = thread({ createdAt: now - 86_400_000, latestUserMessageAt: now - 59_999, updatedAt: now, status: "running", pinned: true, pinnedAt: now });
  try {
    setLocale("en");
    expect(threadAge(chat)).toBe("now");
    expect(threadAge(chat, "ago")).toBe("Just now");
    sidebarNow.set(now + 1);
    expect(threadAge(chat)).toBe("1m");
    expect(threadAge(chat, "ago")).toBe("1m ago");
    setLocale("zh-CN");
    expect(threadAge(chat)).toBe("1分");
    expect(threadAge(chat, "ago")).toBe("1 分钟前");
    expect(threadAge({ ...chat, latestUserMessageAt: now - 3_600_000 })).toBe("1时");
    expect(threadAge({ ...chat, latestUserMessageAt: null })).toBe("1天");
    setSidebarView({ ordering: "created" });
    expect(threadAge(chat)).toBe("1天");
  } finally {
    sidebarNow.set(now);
    setSidebarView({ ordering: "updated" });
    setLocale("en");
  }
});

test("equal timestamps keep the same order across environments and updates", () => {
  const local = thread({ threadId: "same", createdAt: 1, pinnedAt: 2 });
  const remote = { ...local, envId: "remote" };
  const another = { ...local, threadId: "other" };
  const rows = [local, remote, another];
  const reversed = [another, remote, local];
  expect(sortThreads(rows)).toEqual(sortThreads(reversed));
  expect(sortThreads(rows, "pinned")).toEqual(sortThreads(reversed, "pinned"));
});

test("child rows sort within one environment and omit side chats", () => {
  const parent = thread({ threadId: "parent" });
  const first = thread({ parentThreadId: "parent", createdAt: 2 });
  const second = thread({ parentThreadId: "parent", createdAt: 1, updatedAt: 3 });
  const remote = thread({ envId: "remote", parentThreadId: "parent" });
  const side = thread({ parentThreadId: "parent", creationSource: "sideChat" });
  const children = childrenByParent([parent, second, remote, side, first]);
  expect(children.get("local/parent")).toEqual([first, second]);
  expect(children.get("remote/parent")).toEqual([remote]);
});

test("a project lists every thread up to the preview count", () => {
  const roots = list(PROJECT_PREVIEW_COUNT);
  expect(previewThreads(roots, "preview", none)).toEqual({ shown: roots, hidden: 0, step: "preview", next: null });
});

test("a few threads past the preview count open all at once", () => {
  const roots = list(PROJECT_PREVIEW_COUNT + 3);
  expect(previewThreads(roots, "preview", none)).toEqual({ shown: roots.slice(0, PROJECT_PREVIEW_COUNT), hidden: 3, step: "preview", next: "all" });
  expect(previewThreads(roots, "all", none)).toEqual({ shown: roots, hidden: 0, step: "all", next: "preview" });
});

test("a long project shows one more page before listing everything", () => {
  const total = PROJECT_PREVIEW_COUNT + EXPAND_ALL_WITHIN + 30;
  const roots = list(total);
  expect(previewThreads(roots, "preview", none)).toMatchObject({ hidden: total - PROJECT_PREVIEW_COUNT, step: "preview", next: "more" });
  const more = previewThreads(roots, "more", none);
  expect(more.shown).toEqual(roots.slice(0, PROJECT_PREVIEW_COUNT + PROJECT_PAGE_COUNT));
  expect(more).toMatchObject({ hidden: total - PROJECT_PREVIEW_COUNT - PROJECT_PAGE_COUNT, step: "more", next: "all" });
  expect(previewThreads(roots, "all", none)).toEqual({ shown: roots, hidden: 0, step: "all", next: "preview" });
});

test("a project that shrank to the expand-all limit lists everything instead of another page", () => {
  const roots = list(PROJECT_PREVIEW_COUNT + EXPAND_ALL_WITHIN);
  expect(previewThreads(roots, "preview", none).next).toBe("all");
  expect(previewThreads(roots, "more", none)).toEqual({ shown: roots, hidden: 0, step: "all", next: "preview" });
});

test("the open thread stays listed and is not counted as hidden", () => {
  const roots = list(PROJECT_PREVIEW_COUNT + 2);
  const open = roots[PROJECT_PREVIEW_COUNT + 1];
  const preview = previewThreads(roots, "preview", () => open);
  expect(preview.shown).toEqual([...roots.slice(0, PROJECT_PREVIEW_COUNT), open]);
  expect(preview.hidden).toBe(1);
  const long = list(PROJECT_PREVIEW_COUNT + PROJECT_PAGE_COUNT + EXPAND_ALL_WITHIN);
  const far = long[long.length - 1];
  const more = previewThreads(long, "more", () => far);
  expect(more.shown).toEqual([...long.slice(0, PROJECT_PREVIEW_COUNT + PROJECT_PAGE_COUNT), far]);
  expect(more.hidden).toBe(EXPAND_ALL_WITHIN - 1);
});

test("no show more row when only the open thread is past the preview", () => {
  const roots = list(PROJECT_PREVIEW_COUNT + 1);
  const open = roots[PROJECT_PREVIEW_COUNT];
  expect(previewThreads(roots, "preview", () => open)).toEqual({ shown: roots, hidden: 0, step: "preview", next: null });
  expect(previewThreads(roots, "all", () => open).next).toBeNull();
});

test("a chat being created takes one of the preview places", () => {
  const roots = list(PROJECT_PREVIEW_COUNT);
  expect(previewThreads(roots, "preview", none, 1)).toEqual({ shown: roots.slice(0, PROJECT_PREVIEW_COUNT - 1), hidden: 1, step: "preview", next: "all" });
  const open = roots[PROJECT_PREVIEW_COUNT - 1];
  expect(previewThreads(roots, "preview", () => open, 1)).toEqual({ shown: roots, hidden: 0, step: "preview", next: null });
  expect(previewThreads(roots, "preview", none, PROJECT_PREVIEW_COUNT + 1).shown).toEqual([]);
});

test("a preview resolves the current child once and keeps its parent in the same environment", () => {
  const roots = list(PROJECT_PREVIEW_COUNT);
  const local = thread({ threadId: "root" });
  const remote = thread({ threadId: "root", envId: "remote" });
  let reads = 0;
  const preview = previewThreads([...roots, local, remote], "preview", () => {
    reads++;
    return thread({ parentThreadId: "root", envId: "remote" });
  });
  expect(reads).toBe(1);
  expect(preview.shown).toEqual([...roots, remote]);
  expect(preview.hidden).toBe(1);
});

test("a new title only changes that sidebar entry and preserves other entries across moves", () => {
  const a = thread({ threadId: "a" });
  const b = thread({ threadId: "b" });
  const list = signal([a, b]);
  const { rows } = threadRows(list, value => value.threadId);
  const previous = rows();
  list.set([{ ...b, title: "Changed title" }, a]);
  expect(rows()[0]?.item.title).toBe("Changed title");
  expect(rows()[1] === previous[0]).toBe(true);
  const same = rows();
  list.set([...list()]);
  expect(rows() === same).toBe(true);
});
