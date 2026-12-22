import { expect, test } from "nsh/test";
import { back, canGoBack, canGoForward, current, emptyHistory, forward, push, type History, type Place } from "./history";

const a: Place = { kind: "thread", envId: "local", threadId: "a" };
const b: Place = { kind: "thread", envId: "local", threadId: "b" };
const c: Place = { kind: "thread", envId: "local", threadId: "c" };
const fresh: Place = { kind: "new", session: null };
const always = () => true;

function walk(...places: Place[]): History {
  return places.reduce(push, emptyHistory);
}

test("pushing records places in order and ignores a repeat of the current one", () => {
  const history = walk(a, a, b, fresh, fresh);
  expect(history.entries).toEqual([a, b, fresh]);
  expect(current(history)).toEqual(fresh);
  expect(canGoBack(history, always)).toBe(true);
  expect(canGoForward(history, always)).toBe(false);
});

test("an empty history goes nowhere", () => {
  expect(current(emptyHistory)).toBeNull();
  expect(back(emptyHistory, always)).toBeNull();
  expect(forward(emptyHistory, always)).toBeNull();
  expect(canGoBack(emptyHistory, always)).toBe(false);
});

test("back and forward move without adding entries", () => {
  const history = walk(a, b, c);
  const once = back(history, always);
  expect(once && current(once)).toEqual(b);
  const twice = once && back(once, always);
  expect(twice && current(twice)).toEqual(a);
  expect(twice && back(twice, always)).toBeNull();
  const again = twice && forward(twice, always);
  expect(again && current(again)).toEqual(b);
  expect(again?.entries).toEqual([a, b, c]);
});

test("pushing after going back drops the forward entries", () => {
  const history = walk(a, b, c);
  const stepped = back(history, always);
  expect(stepped).not.toBeNull();
  const next = push(stepped ?? history, fresh);
  expect(next.entries).toEqual([a, b, fresh]);
  expect(canGoForward(next, always)).toBe(false);
});

test("pushing the place that back already shows keeps the forward entries", () => {
  const stepped = back(walk(a, b), always);
  expect(stepped).not.toBeNull();
  const same = push(stepped ?? emptyHistory, a);
  expect(same.entries).toEqual([a, b]);
  expect(canGoForward(same, always)).toBe(true);
});

test("places that no longer exist are skipped in both directions", () => {
  const gone = (place: Place) => !(place.kind === "thread" && place.threadId === "b");
  const history = walk(a, b, c);
  const stepped = back(history, gone);
  expect(stepped && current(stepped)).toEqual(a);
  const ahead = stepped && forward(stepped, gone);
  expect(ahead && current(ahead)).toEqual(c);
  const onlyGone = walk(b, c);
  expect(canGoBack(onlyGone, gone)).toBe(false);
  expect(back(onlyGone, gone)).toBeNull();
});

test("threads are told apart by environment as well as id", () => {
  const remote: Place = { kind: "thread", envId: "remote", threadId: "a" };
  expect(walk(a, remote).entries).toEqual([a, remote]);
});

test("the history keeps a bounded number of entries", () => {
  const places: Place[] = Array.from({ length: 150 }, (_, index) => ({ kind: "thread", envId: "local", threadId: `t${index}` }));
  const history = walk(...places);
  expect(history.entries.length).toBe(100);
  expect(current(history)).toEqual(places[149] ?? null);
  expect(history.entries[0]).toEqual(places[50]);
});

const opened = (number: number, followed: boolean): Place => ({ kind: "forge", page: "all", opened: {
  followed, entry: { kind: "issues", url: `https://github.com/example/repo/issues/${number}`,
    target: { envId: "local", projectId: "p", host: "github.com", repository: "example/repo", number } },
} });

test("choosing rows on the Review page replaces its place", () => {
  const history = walk(a, opened(1, false), opened(2, false));
  expect(history.entries).toEqual([a, opened(2, false)]);
});

test("following a link inside the Review page can be undone", () => {
  const history = walk(a, opened(1, false), opened(2, true));
  const returned = back(history, always);
  expect(returned && current(returned)).toEqual(opened(1, false));
});
