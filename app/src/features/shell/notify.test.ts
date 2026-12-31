import { expect, test } from "nsh/test";
import type { ThreadView } from "../../store/types";
import { finishedThreads } from "./notify";

function thread(extra: Partial<ThreadView>): ThreadView {
  return { envId: "local", threadId: "t", status: "completed", busy: false, backgroundWaiting: false, runningSubagents: 0, relayedChildren: [], ...extra } as ThreadView;
}

test("done waits until held background work ends", () => {
  const running = thread({ status: "running", busy: true });
  const held = thread({ backgroundWaiting: true });
  const settled = thread({});
  expect(finishedThreads([running], [held])).toEqual([]);
  expect(finishedThreads([held], [settled])).toEqual([settled]);
  expect(finishedThreads([settled], [settled])).toEqual([]);
});

test("a failure is announced even while background work is held", () => {
  const failed = thread({ status: "failed", backgroundWaiting: true });
  expect(finishedThreads([thread({ status: "running", busy: true })], [failed])).toEqual([failed]);
});

test("stopping background work is not announced as done", () => {
  expect(finishedThreads([thread({ backgroundWaiting: true })], [thread({ status: "cancelled" })])).toEqual([]);
});

test("a remote thread finishing cannot announce its namesake in another environment", () => {
  const running = thread({ envId: "remote", busy: true, status: "running" });
  const done = thread({ envId: "remote" });
  expect(finishedThreads([running], [thread({}), done])).toEqual([done]);
});
