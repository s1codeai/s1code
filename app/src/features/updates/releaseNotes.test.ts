import { expect, test } from "nsh/test";
import { releaseMarkdown } from "./releaseNotes";

test("release notes shorten the links GitHub generates", async () => {
  const notes = [
    "## What's Changed",
    "* **Retry** interrupted downloads by @one in https://github.com/example/app/pull/10",
    "**Full Changelog**: https://github.com/example/app/compare/v1...v2",
  ].join("\r\n");
  expect(releaseMarkdown(notes)).toContain("by @one [#10](https://github.com/example/app/pull/10)");
  expect(releaseMarkdown(notes)).toContain("[Full Changelog](https://github.com/example/app/compare/v1...v2)");
});
