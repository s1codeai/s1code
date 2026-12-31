import { expect, test } from "nsh/test";
import { guessPick, pickNames, searchPicks, nextColor } from "./look";

test("a name picks the icon its longest known word stands for", () => {
  expect(guessPick("终端性能")).not.toBeNull();
  expect(guessPick("0.2 发布")).toBe("rocket");
  expect(guessPick("Database cleanup")).toBe("database");
  expect(guessPick("Apiary notes")).toBeNull();
  expect(guessPick("Zebra")).toBeNull();
});

test("the picker finds an icon by either language and lists all without a query", () => {
  expect(searchPicks(" ")).toEqual(pickNames);
  expect(searchPicks("火箭")).toEqual(["rocket"]);
  expect(searchPicks("ROCK")).toEqual(["rocket"]);
  expect(searchPicks("nothing like this")).toEqual([]);
});

test("a new project takes a colour the others don't use yet", () => {
  expect(nextColor([])).toBe("purple");
  expect(nextColor(["purple", undefined, null])).toBe("blue");
  expect(nextColor(["purple", "blue", "orange", "green", "pink", "cyan", "red", "yellow"])).toBe("purple");
});
