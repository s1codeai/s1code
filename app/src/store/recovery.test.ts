import { expect, test } from "nsh/test";
import { RECONNECT_GRACE_MS, recoveryTracker } from "./recovery";

function clock() {
  const due: { ms: number; run: () => void }[] = [];
  return {
    after(ms: number, run: () => void) {
      const entry = { ms, run };
      due.push(entry);
      return () => {
        const at = due.indexOf(entry);
        if (at >= 0) due.splice(at, 1);
      };
    },
    elapse() {
      for (const entry of due.splice(0)) entry.run();
    },
    waits: () => due.map((entry) => entry.ms),
  };
}

test("a reconnect that finishes inside the grace period never counts as an interruption", () => {
  const time = clock();
  const recovery = recoveryTracker(time.after);
  recovery.track("mac", "online");
  recovery.track("mac", "reconnecting");
  expect(time.waits()).toEqual([RECONNECT_GRACE_MS]);
  expect(recovery.interrupted("mac", "reconnecting")).toBe(false);
  recovery.track("mac", "connecting");
  expect(time.waits()).toEqual([RECONNECT_GRACE_MS]);
  expect(recovery.interrupted("mac", "connecting")).toBe(false);
  recovery.track("mac", "online");
  expect(time.waits()).toEqual([]);
  expect(recovery.interrupted("mac", "online")).toBe(false);
});

test("a reconnect that outlasts the grace period stays an interruption until it is online again", () => {
  const time = clock();
  const recovery = recoveryTracker(time.after);
  recovery.track("mac", "reconnecting");
  time.elapse();
  expect(recovery.interrupted("mac", "reconnecting")).toBe(true);
  recovery.track("mac", "connecting");
  expect(time.waits()).toEqual([]);
  expect(recovery.interrupted("mac", "connecting")).toBe(true);
  recovery.track("mac", "online");
  expect(recovery.interrupted("mac", "online")).toBe(false);
  recovery.track("mac", "reconnecting");
  expect(recovery.interrupted("mac", "reconnecting")).toBe(false);
});

test("states that will not recover by themselves are interruptions at once", () => {
  const time = clock();
  const recovery = recoveryTracker(time.after);
  for (const connection of ["blocked", "offline", "available"] as const) {
    recovery.track("mac", connection);
    expect(recovery.interrupted("mac", connection)).toBe(true);
  }
  expect(time.waits()).toEqual([]);
  expect(recovery.interrupted("gone", undefined)).toBe(true);
});

test("a machine counts as unanswered until its first try ends or it was online once", () => {
  const time = clock();
  const recovery = recoveryTracker(time.after);
  recovery.track("mac", "connecting");
  expect(recovery.unanswered("mac", "connecting", false)).toBe(true);
  time.elapse();
  expect(recovery.unanswered("mac", "connecting", false)).toBe(true);
  expect(recovery.unanswered("mac", "connecting", true)).toBe(false);
  expect(recovery.unanswered("mac", "blocked", false)).toBe(false);
  recovery.track("mac", "online");
  recovery.track("mac", "reconnecting");
  expect(recovery.unanswered("mac", "reconnecting", false)).toBe(false);
});
