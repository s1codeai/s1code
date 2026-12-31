import { expect, test } from "nsh/test";
import { resultExcerpt } from "./ThreadResults";

test("the visible result snapshot keeps complete lines at either edge of a long excerpt", () => {
  const lines = "one test\n".repeat(2500);
  const source = "start\n" + lines + "last failure";
  const tail = resultExcerpt(source, "output");
  expect(tail.length <= 16000).toBe(true);
  expect(tail.endsWith("last failure")).toBe(true);
  expect(tail.split("\n")[1]).toBe("one test");
  const head = resultExcerpt(source, "code");
  expect(head.startsWith("start\n")).toBe(true);
  expect(head.split("\n").at(-2)).toBe("one test");
  expect(head.length <= 16000).toBe(true);
  expect(resultExcerpt("short", "output")).toBe("short");
  for (const format of ["output", "text"] as const) {
    const snapshot = resultExcerpt("🍊".repeat(12000), format);
    expect(snapshot.length <= 16000).toBe(true);
    expect(/[\uD800-\uDFFF]/.test(snapshot.replaceAll("🍊", ""))).toBe(false);
  }
});
