import { expect, test } from "nsh/test";
import { breakLine, continues, nest, styleLines, type LineChange } from "./markdownLines";

function applied(lines: string[], change: LineChange | null, line = 0, column = 0): string[] {
  if (!change) return lines;
  const out = [...lines];
  for (const { line: at, from, to, text } of change.edits) out[at] = (out[at] ?? "").slice(0, from) + text + (out[at] ?? "").slice(to);
  if (change.split === undefined) return out;
  const text = out[line] ?? "";
  return [...out.slice(0, line), text.slice(0, column), change.split + text.slice(column), ...out.slice(line + 1)];
}

const broken = (lines: string[], line = lines.length - 1, column = (lines[line] ?? "").length) =>
  applied(lines, breakLine(lines, line, column), line, column);

test("a new line continues the list, the task or the quote it leaves", () => {
  expect(broken(["1. one"])).toEqual(["1. one", "2. "]);
  expect(broken(["9) nine"])).toEqual(["9) nine", "10) "]);
  expect(broken(["1、先做这个"])).toEqual(["1、先做这个", "2、"]);
  expect(broken(["- one"])).toEqual(["- one", "- "]);
  expect(broken(["- [x] done"])).toEqual(["- [x] done", "- [ ] "]);
  expect(broken(["  * deep"])).toEqual(["  * deep", "  * "]);
  expect(broken(["1. one", "    a. deep"])).toEqual(["1. one", "    a. deep", "    b. "]);
  expect(broken(["  a. x", "    i. y"])).toEqual(["  a. x", "    i. y", "    ii. "]);
  expect(broken(["    iii. y"])).toEqual(["    iii. y", "    iv. "]);
  expect(broken(["  h. x", "  i. y"])).toEqual(["  h. x", "  i. y", "  j. "]);
  expect(broken(["a. sentence"])).toEqual(["a. sentence"]);
  expect(broken(["> said"])).toEqual(["> said", "> "]);
  expect(broken(["1. split here"], 0, 8)).toEqual(["1. split", "2.  here"]);
  expect(broken(["plain"])).toEqual(["plain"]);
  expect(broken(["1. one"], 0, 1)).toEqual(["1. one"]);
  expect(broken(["---"])).toEqual(["---"]);
});

test("a new line in the middle of a list renumbers what follows it", () => {
  expect(broken(["1. a", "2. b", "3. c", "", "3. other"], 0)).toEqual(["1. a", "2. ", "3. b", "4. c", "", "3. other"]);
  expect(broken(["1. a", "   - deep", "2. b"], 0)).toEqual(["1. a", "2. ", "   - deep", "3. b"]);
});

test("a new line on an empty item leaves the list one level at a time", () => {
  expect(broken(["1. a", "2. "])).toEqual(["1. a", ""]);
  expect(broken(["1. a", "   - "])).toEqual(["1. a", "2. "]);
  expect(broken(["> a", "> "])).toEqual(["> a", ""]);
});

test("code keeps its indentation and never counts as a list", () => {
  expect(broken(["```", "  1. a"])).toEqual(["```", "  1. a", "  "]);
  expect(broken(["```", "1. a"])).toEqual(["```", "1. a"]);
  expect(continues(["```", "1. a"], 1)).toBe(false);
});

const nested = (lines: string[], first: number, last: number, outward: boolean) => applied(lines, nest(lines, first, last, outward));

test("Tab nests items under the one above and Shift+Tab brings them back", () => {
  expect(nested(["1. a", "2. b", "3. c"], 1, 1, false)).toEqual(["1. a", "   1. b", "2. c"]);
  expect(nested(["1. a", "2. b", "3. c"], 1, 2, false)).toEqual(["1. a", "   1. b", "   2. c"]);
  expect(nested(["1. a", "   1. b", "2. c"], 2, 2, false)).toEqual(["1. a", "   1. b", "   2. c"]);
  expect(nested(["1. a", "   1. b", "2. c"], 1, 1, true)).toEqual(["1. a", "2. b", "3. c"]);
  expect(nested(["- a", "- b"], 1, 1, false)).toEqual(["- a", "  - b"]);
  expect(nested(["- a", "  1. b"], 1, 1, true)).toEqual(["- a", "- b"]);
  expect(nested(["1. a", "2. b"], 0, 0, false)).toEqual(["1. a", "2. b"]);
  expect(nested(["1. a", "2. b"], 0, 1, true)).toEqual(["1. a", "2. b"]);
});

test("lines take a format, swap it for another and give it back", () => {
  const styled = (lines: string[], style: Parameters<typeof styleLines>[3]) => {
    const next = [...lines];
    for (const { line, from, to, text } of styleLines(lines, 0, lines.length - 1, style).edits) next[line] = (next[line] ?? "").slice(0, from) + text + (next[line] ?? "").slice(to);
    return next;
  };
  expect(styled(["one", "- two"], "check")).toEqual(["- [ ] one", "- [ ] two"]);
  expect(styled(["- [ ] one"], "heading")).toEqual(["## one"]);
  expect(styled(["## one", "## two"], "heading")).toEqual(["one", "two"]);
  expect(styled(["> one"], "text")).toEqual(["one"]);
  expect(styled(["```", "a", "```"], "bullet")[1]).toBe("a");
});
