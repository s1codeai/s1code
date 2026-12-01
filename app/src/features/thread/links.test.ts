import { expect, test } from "nsh/test";
import { threadTarget } from "./links";

test("thread links open their thread", () => {
  expect(threadTarget("s1-thread://v2/local/thr_A")).toEqual({ envId: "local", threadId: "thr_A" });
  expect(threadTarget("s1-thread://v1/thr_B")).toEqual({ envId: "local", threadId: "thr_B" });
  expect(threadTarget("s1-context://v1/thread/thr_C")).toEqual({ envId: "local", threadId: "thr_C" });
  expect(threadTarget("https://example.com/a")).toBeNull();
  expect(threadTarget("s1-thread://v2/local")).toBeNull();
});
