import { expect, test } from "nsh/test";
import type { ThreadView } from "../../store/types";
import { rowState, rowStates } from "./view";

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
