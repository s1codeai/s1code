import { expect, test } from "nsh/test";
import type { ThreadView } from "../../store/types";
import { PROJECT_PREVIEW_COUNT, previewThreads, rowState, rowStates } from "./view";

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

test("background work that does not hold leaves the row done", () => {
  expect(rowState(thread({ background: [{ taskId: "s", kind: "command", holds: false }] as ThreadView["background"] }))).toBe("done");
});

test("waiting is a filterable sidebar state", () => {
  expect(rowStates).toContain("waiting");
});

const list = (count: number) => Array.from({ length: count }, (_, index) => thread({ threadId: `t${index}` }));
const none = () => false;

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
  const preview = previewThreads(roots, false, (entry) => entry === open);
  expect(preview.shown).toEqual([...roots.slice(0, PROJECT_PREVIEW_COUNT), open]);
  expect(preview.hidden).toBe(1);
});

test("no show more row when only the open thread is past the preview", () => {
  const roots = list(PROJECT_PREVIEW_COUNT + 1);
  const open = roots[PROJECT_PREVIEW_COUNT];
  expect(previewThreads(roots, false, (entry) => entry === open)).toEqual({ shown: roots, hidden: 0, canShowLess: false });
  expect(previewThreads(roots, true, (entry) => entry === open).canShowLess).toBe(false);
});
