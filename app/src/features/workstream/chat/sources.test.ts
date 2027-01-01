import { expect, test } from "nsh/test";
import { createLinkTagger } from "../../thread/links";
import { chatLink, withSources } from "./sources";

const link = chatLink({ envId: "local", threadId: "thr_A" }, "Measure startup");

test("the chats a message comes from follow its last words", () => {
  expect(withSources("Done: 250 ms.\n", [link])).toBe(`Done: 250 ms. ${link}`);
  expect(withSources("- one\n- two", [link, link])).toBe(`- one\n- two ${link} ${link}`);
  expect(withSources("Done.", [])).toBe("Done.");
});

test("a table, code or picture at the end keeps its shape", () => {
  for (const block of ["| a |\n| - |\n| 1 |", "```\ncode\n```", "```\nunfinished", "![chart](a.png)", "Text\n\n---"]) {
    expect(withSources(block, [link])).toBe(`${block}\n\n${link}`);
  }
});

test("any title becomes one reference", () => {
  const tagged = createLinkTagger()(withSources("Done.", [chatLink({ envId: "local", threadId: "thr_A" }, "Fix [list] `rows`\n<fast>")]), undefined, false);
  expect(tagged).toBe('Done. <s1link kind="thread" href="s1-thread%3A%2F%2Fv2%2Flocal%2Fthr_A">Fix (list)  rows  &lt;fast&gt;</s1link>');
});
