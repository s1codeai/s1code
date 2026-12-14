import { expect, test } from "nsh/test";
import type { ThreadView } from "../../store/types";
import { childrenByParent, listed, PROJECT_PREVIEW_COUNT, previewThreads, resetFilters, rowState, rowStates, setSidebarView } from "./view";

function thread(extra: Partial<ThreadView>): ThreadView {
  return {
    envId: "local",
    threadId: `t-${Math.random()}`,
    title: "",
    status: "completed",
    busy: false,
    backgroundWaiting: false,
    background: [],
    updatedAt: 0,
    archived: false,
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

test("waiting is a filterable sidebar state", () => {
  expect(rowStates).toContain("waiting");
});

test("the default list skips state lookups and excludes pinned and archived threads", () => {
  let reads = 0;
  const visible: ThreadView = {
    ...thread({}),
    get status() {
      reads++;
      return "completed" as const;
    },
  };
  const archived = thread({ archived: true, status: "failed" });
  const rows = [visible, archived, thread({ pinned: true })];
  const result = listed(rows);
  expect(reads).toBe(0);
  expect(result).toEqual([visible]);
  try {
    setSidebarView({ archived: true, hidden: ["done"] });
    expect(listed(rows)).toEqual([archived]);
  } finally {
    resetFilters();
  }
  expect(listed(rows)).toEqual([visible]);
});

const list = (count: number) => Array.from({ length: count }, (_, index) => thread({ threadId: `t${index}` }));
const none = () => undefined;

test("child rows keep their order within one environment and omit side chats", () => {
  const parent = thread({ threadId: "parent" });
  const first = thread({ parentThreadId: "parent" });
  const second = thread({ parentThreadId: "parent" });
  const remote = thread({ envId: "remote", parentThreadId: "parent" });
  const side = thread({ parentThreadId: "parent", creationSource: "sideChat" });
  const children = childrenByParent([parent, first, remote, side, second]);
  expect(children.get("local/parent")).toEqual([first, second]);
  expect(children.get("remote/parent")).toEqual([remote]);
});

test("a project lists every thread up to the preview count", () => {
  const roots = list(PROJECT_PREVIEW_COUNT);
  expect(previewThreads(roots, false, none)).toEqual({ shown: roots, hidden: 0, canShowLess: false });
});

test("threads past the preview count fold behind show more", () => {
  const roots = list(PROJECT_PREVIEW_COUNT + 3);
  const preview = previewThreads(roots, false, none);
  expect(preview.shown).toEqual(roots.slice(0, PROJECT_PREVIEW_COUNT));
  expect(preview.hidden).toBe(3);
  expect(preview.canShowLess).toBe(false);
});

test("show all lists every thread and offers show less", () => {
  const roots = list(PROJECT_PREVIEW_COUNT + 3);
  expect(previewThreads(roots, true, none)).toEqual({ shown: roots, hidden: 0, canShowLess: true });
});

test("the open thread stays listed and is not counted as hidden", () => {
  const roots = list(PROJECT_PREVIEW_COUNT + 2);
  const open = roots[PROJECT_PREVIEW_COUNT + 1];
  const preview = previewThreads(roots, false, () => open);
  expect(preview.shown).toEqual([...roots.slice(0, PROJECT_PREVIEW_COUNT), open]);
  expect(preview.hidden).toBe(1);
});

test("no show more row when only the open thread is past the preview", () => {
  const roots = list(PROJECT_PREVIEW_COUNT + 1);
  const open = roots[PROJECT_PREVIEW_COUNT];
  expect(previewThreads(roots, false, () => open)).toEqual({ shown: roots, hidden: 0, canShowLess: false });
  expect(previewThreads(roots, true, () => open).canShowLess).toBe(false);
});

test("a preview resolves the current child once and keeps its parent in the same environment", () => {
  const roots = list(PROJECT_PREVIEW_COUNT);
  const local = thread({ threadId: "root" });
  const remote = thread({ threadId: "root", envId: "remote" });
  let reads = 0;
  const preview = previewThreads([...roots, local, remote], false, () => {
    reads++;
    return thread({ parentThreadId: "root", envId: "remote" });
  });
  expect(reads).toBe(1);
  expect(preview.shown).toEqual([...roots, remote]);
  expect(preview.hidden).toBe(1);
});
