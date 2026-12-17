import { expect, test } from "nsh/test";
import { releaseHighlights, releaseMarkdown } from "./releaseNotes";

test("release previews keep titles and skip generated GitHub metadata", async () => {
  const notes = [
    "## What's Changed",
    "* **Retry** interrupted downloads by @one in https://github.com/example/app/pull/10",
    "* Keep `README.md` open by @two in https://github.com/example/app/pull/12",
    "## New Contributors",
    "* @one made their first contribution",
    "**Full Changelog**: https://github.com/example/app/compare/v1...v2",
  ].join("\r\n");
  expect(releaseHighlights(notes)).toEqual(["Retry interrupted downloads", "Keep README.md open"]);
  expect(releaseMarkdown(notes)).toContain("by @one [#10](https://github.com/example/app/pull/10)");
  expect(releaseMarkdown(notes)).toContain("[Full Changelog](https://github.com/example/app/compare/v1...v2)");
  expect(releaseHighlights("Changes\n**Full Changelog**: https://github.com/example/app")).toEqual(["Changes"]);
});

test("release previews accept localized package notes and skip examples", async () => {
  expect(releaseHighlights("## Highlights\n- [Open files](https://example.com)\n~~~\ncode\n~~~\nMore fixes"))
    .toEqual(["Open files", "More fixes"]);
  expect(releaseHighlights("  \n ---\n")).toEqual([]);
});
