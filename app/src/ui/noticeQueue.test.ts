import { expect, test } from "nsh/test";
import { arrive, leave, noNotices, noticeLife, withdraw, type Notice, type NoticeKind, type Notices } from "./noticeQueue";

const notice = (kind: NoticeKind, key: string = kind): Notice => ({
  kind, key, icon: "check", text: (count) => `${key} ${count}`, parts: [{}], left: noticeLife[kind],
});

const after = (...arrivals: Notice[]) => arrivals.reduce<Notices>((state, next) => arrive(state, next).next, noNotices);
const keys = ({ shown, waiting }: Notices) => [shown?.key ?? null, ...waiting.map((entry) => entry.key)];

test("a copy or a failure takes the place of the last one", () => {
  expect(keys(after(notice("copied"), notice("failed")))).toEqual(["failed"]);
  expect(keys(after(notice("failed"), notice("copied")))).toEqual(["copied"]);
});

test("an undo waits behind a copy and returns with the time it had left", () => {
  const undo = { ...notice("undo", "done"), left: 4_200 };
  const state = after(undo, notice("copied"), notice("failed"));
  expect(keys(state)).toEqual(["failed", "done"]);
  expect(leave(state)).toEqual({ shown: undo, waiting: [] });
});

test("undos of one kind add up, also while they wait", () => {
  const state = after(notice("undo", "done"), notice("copied"), notice("undo", "done"), notice("undo", "done"));
  expect(keys(state)).toEqual(["done"]);
  expect(state.shown?.parts.length).toBe(3);
});

test("a different undo ends the earlier one for good", () => {
  const { next, dropped } = arrive(after(notice("undo", "done"), notice("copied")), notice("undo", "draft"));
  expect(keys(next)).toEqual(["draft"]);
  expect(dropped.map((entry) => entry.key)).toEqual(["done"]);
});

test("an undo that no longer applies leaves the others alone", () => {
  const [first, second] = [notice("undo", "done"), notice("undo", "done")];
  const state = after(first, second);
  const [gone, kept] = [first.parts[0] ?? {}, second.parts[0] ?? {}];
  const one = withdraw(state, gone);
  expect(one.shown?.parts).toEqual([kept]);
  expect(keys(withdraw(one, kept))).toEqual([null]);
  const covered = withdraw(withdraw(after(first, second, notice("failed")), gone), kept);
  expect(keys(covered)).toEqual(["failed"]);
});

test("a background problem never interrupts, adds up and outlasts an undo", () => {
  const state = after(notice("undo", "done"), notice("problem"), notice("problem"));
  expect(keys(state)).toEqual(["done", "problem"]);
  expect(state.waiting[0]?.parts.length).toBe(2);
  expect(keys(after(notice("undo", "done"), notice("problem"), notice("undo", "draft")))).toEqual(["draft", "problem"]);
  expect(keys(after(notice("problem"), notice("problem")))).toEqual(["problem"]);
});
