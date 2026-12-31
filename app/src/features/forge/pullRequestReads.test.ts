import { expect, test } from "nsh/test";
import type { PullRequestPanelView } from "../../store/types";
import { awaitsChecks, checkDelay, readDelay, settleDelay } from "./pullRequestReads";

test("running checks are read less often the longer they take", () => {
  expect([0, 59_999, 60_000, 299_999, 300_000, 3_600_000].map(checkDelay)).toEqual([15_000, 15_000, 30_000, 30_000, 60_000, 60_000]);
});

test("a window beside another app reads running checks once a minute, a settled pull request every five", () => {
  expect(readDelay({ waiting: true, focused: true, waited: 0 })).toBe(15_000);
  expect(readDelay({ waiting: true, focused: false, waited: 0 })).toBe(60_000);
  expect(readDelay({ waiting: false, focused: true, waited: 0 })).toBe(300_000);
});

test("a finished action is confirmed with four reads at most", () => {
  const at: number[] = [];
  for (let elapsed = 0; elapsed < 15_000;) {
    elapsed += settleDelay(elapsed);
    at.push(elapsed);
  }
  expect(at).toEqual([1_500, 4_000, 9_000, 15_000]);
});

test("only an open pull request with unsettled checks or mergeability keeps polling", () => {
  const panel = (change: Partial<PullRequestPanelView>) => ({ state: "open", checks: [], checksState: "passing", ...change }) as PullRequestPanelView;
  expect(awaitsChecks(undefined)).toBe(false);
  expect(awaitsChecks(panel({}))).toBe(false);
  expect(awaitsChecks(panel({ checksState: "pending" }))).toBe(true);
  expect(awaitsChecks(panel({ state: "merged", checksState: "pending" }))).toBe(false);
  expect(awaitsChecks(panel({ focus: "verifyMerge", mergeability: "unknown" }))).toBe(true);
  expect(awaitsChecks(panel({ focus: "verifyMerge", mergeability: "mergeable" }))).toBe(false);
});
