import { expect, test } from "nsh/test";
import { plainMarkdown, resultPreview } from "./preview";

test("inline markdown collapses to plain text", async () => {
  expect(plainMarkdown("**Done.** Fixed `parse_line` in [parser.rs](./src/parser.rs)")).toBe("Done. Fixed parse_line in parser.rs");
  expect(plainMarkdown("## Summary")).toBe("Summary");
  expect(plainMarkdown("- *trimmed* keys and __values__")).toBe("trimmed keys and values");
  expect(plainMarkdown("snake_case_name stays")).toBe("snake_case_name stays");
  expect(plainMarkdown("2 * 3 * 4")).toBe("2 * 3 * 4");
});

test("the preview skips empty, heading-rule and fenced lines and reports more content", async () => {
  expect(resultPreview("**All tests pass.**")).toEqual({ text: "All tests pass.", more: false });
  expect(resultPreview("\n---\n**Result:** fixed\n\nDetails follow")).toEqual({ text: "Result: fixed", more: true });
  expect(resultPreview("```\ncode\n```\nAfter")).toEqual({ text: "After", more: true });
  const long = resultPreview("a".repeat(120));
  expect(long.more).toBe(true);
  expect(long.text.endsWith("…")).toBe(true);
  expect(resultPreview("")).toEqual({ text: "", more: false });
});
