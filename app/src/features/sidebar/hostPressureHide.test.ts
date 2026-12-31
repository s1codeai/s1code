import { expect, test } from "nsh/test";
import type { HostPressureKind, HostPressureView } from "../../store/types";
import { hide, shownKinds, titleGroups, type Dismissal, type Strained } from "./hostPressureHide";

const HOUR = 60 * 60 * 1000;

function pressure(...warnings: [HostPressureKind, number][]): HostPressureView {
  return { warnings: warnings.map(([kind, since]) => ({ kind, since })), diskFreeBytes: undefined, agentBytes: undefined } as HostPressureView;
}

function strained(envId: string, view: HostPressureView): Strained {
  return { envId, pressure: view, kinds: view.warnings.map((warning) => warning.kind) };
}

test("hiding until it clears lasts only for that episode", () => {
  const now = 1_000;
  const view = pressure(["disk", 10]);
  const hidden = hide([], [strained("local", view)], "untilClear", now);
  expect(hidden).toEqual([{ envId: "local", kind: "disk", since: 10, until: null }]);
  expect(shownKinds(hidden, "local", view, now + 10 * HOUR)).toEqual([]);
  expect(shownKinds(hidden, "local", pressure(["disk", 20]), now)).toEqual(["disk"]);
});

test("a different problem or another machine still shows", () => {
  const hidden = hide([], [strained("local", pressure(["disk", 10]))], "untilClear", 0);
  expect(shownKinds(hidden, "local", pressure(["memory", 5], ["disk", 10]), 0)).toEqual(["memory"]);
  expect(shownKinds(hidden, "env_devbox", pressure(["disk", 10]), 0)).toEqual(["disk"]);
});

test("timed hides expire and are dropped on the next hide", () => {
  const view = pressure(["cpu", 1]);
  const hidden = hide([], [strained("local", view)], "hour", 0);
  expect(shownKinds(hidden, "local", view, HOUR - 1)).toEqual([]);
  expect(shownKinds(hidden, "local", view, HOUR)).toEqual(["cpu"]);
  const next = hide(hidden, [strained("env_devbox", pressure(["io", 2]))], "untilClear", HOUR + 1);
  expect(next.map((dismissal: Dismissal) => dismissal.envId)).toEqual(["env_devbox"]);
});

test("until tomorrow means nine the next local morning", () => {
  const now = new Date(2026, 11, 14, 22, 30).getTime();
  const [hidden] = hide([], [strained("local", pressure(["memory", 1]))], "tomorrow", now);
  expect(hidden?.until).toBe(new Date(2026, 11, 15, 9, 0).getTime());
});

test("several machines are hidden together and replace older hides", () => {
  const first = hide([], [strained("local", pressure(["disk", 1]))], "hour", 0);
  const both = hide(first, [strained("local", pressure(["disk", 1])), strained("env_gpu", pressure(["cpu", 3], ["io", 3]))], "untilClear", 10);
  expect(both).toEqual([
    { envId: "local", kind: "disk", since: 1, until: null },
    { envId: "env_gpu", kind: "cpu", since: 3, until: null },
    { envId: "env_gpu", kind: "io", since: 3, until: null },
  ]);
});

test("cpu and io share one overload title", () => {
  expect(titleGroups(["memory", "cpu", "io"])).toEqual(["memory", "cpu"]);
  expect(titleGroups(["io", "disk"])).toEqual(["io", "disk"]);
});
