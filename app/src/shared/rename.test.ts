import { expect, test } from "nsh/test";
import { renamed } from "./rename";

test("a rename commits the trimmed new name", () => {
  expect(renamed("  Parser fix  ", "fix parser")).toBe("Parser fix");
});

test("an empty or unchanged rename is a no-op", () => {
  expect(renamed("", "fix parser")).toBeNull();
  expect(renamed("   ", "fix parser")).toBeNull();
  expect(renamed("fix parser", "fix parser")).toBeNull();
  expect(renamed(" fix parser ", "fix parser")).toBeNull();
});

test("a multi-line paste keeps only its first line", () => {
  expect(renamed("first line\nsecond line", "old")).toBe("first line");
});
