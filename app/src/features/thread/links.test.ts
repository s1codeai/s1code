import { expect, test } from "nsh/test";
import { codeReference, createLinkTagger, fileTarget, linkReference, threadTarget } from "./links";
import { splitStructured, stripAnsi } from "./ToolDetail";
import { outputLinks, webLinks } from "./WebLinks";

test("terminal redraws cannot append the next screen to a URL", () => {
  const url = "https://example.test/guide";
  const redraw = "\u001b[?25h\u001b[?25l\u001b[6;1H\u001b[?25h\u001b[?25l\u001b[8;38;58t\u001b[H";
  expect(outputLinks(url + redraw + "Windows PowerShell\r\n" + url)).toEqual([url]);
  expect(outputLinks("https://example.test/\u001b[33mguide\u001b[0m")).toEqual([url]);
});

const tagInternalLinks = createLinkTagger();

test("scanning long opaque values does not turn embedded hostnames or code samples into links", () => {
  const value = "Data: " + "a".repeat(8192);
  const plain = `${value}.example:42 a@localhost:1234 example.com/localhost:1234 xlocalhost:80 localhost:123456`;
  expect(tagInternalLinks(plain, "/repo")).toBe(plain);
  const text = `${plain} then app.localhost:4567/path and [file](./lib.ts)`;
  expect(tagInternalLinks(text, "/repo")).toBe(`${plain} then <http://app.localhost:4567/path> and <s1link kind="file" href=".%2Flib.ts">file</s1link>`);
  const links = Array.from({ length: 400 }, (_, n) => `\`[keep](./${n}.ts)\` [read](./${n}.ts)`).join(" ");
  const rendered = tagInternalLinks(links, "/repo");
  expect(rendered.match(/<s1link /g)?.length).toBe(400);
  expect(rendered.match(/\[keep\]/g)?.length).toBe(400);
});

test("a streamed fence before the first link is still honored after edits", () => {
  const stream = createLinkTagger();
  const lines = ["Step: 1", "~~~sh", "localhost:3000", "~~~", "Visit localhost:3456.", "Check [file](./a.ts)"];
  let text = "";
  for (const line of lines) {
    text += line + "\n";
    expect(stream(text, "/repo", true)).toBe(tagInternalLinks(text, "/repo"));
  }
  const updated = text.replace("~~~sh", "Now outside");
  expect(stream(updated, "/repo", true)).toBe(tagInternalLinks(updated, "/repo"));
});

test("streaming link markup matches full rendering across fences, rewrites and workspace changes", () => {
  const stream = createLinkTagger();
  const lines = [
    "Review [parser](/repo/src/parser.rs).",
    "~~~md",
    "[do not tag](./hidden.md)",
    "~~~~",
    "See `[literal](./literal)` and https://github.com/a/b/pull/3",
    "测试 [notes](./docs/notes.md)",
  ].join("\n");
  for (let end = 0; end <= lines.length; end++) {
    const text = lines.slice(0, end);
    expect(stream(text, "/repo", true)).toBe(tagInternalLinks(text, "/repo"));
  }
  expect(stream(lines, "/other", true)).toBe(tagInternalLinks(lines, "/other"));
  const edited = lines.replace("~~~md", "Changed");
  expect(stream(edited, "/other", true)).toBe(tagInternalLinks(edited, "/other"));
  expect(stream(edited, "/other", false)).toBe(tagInternalLinks(edited, "/other"));
});

test("file references written as HTML become file links", () => {
  const link = (path: string, label: string) => `<s1link kind="file" href="${encodeURIComponent(path)}">${label}</s1link>`;
  expect(tagInternalLinks('<a href="/opt/cursor/artifacts/report.html">Styled report</a>', "/repo"))
    .toBe(link("/opt/cursor/artifacts/report.html", "Styled report"));
  expect(tagInternalLinks('See <video controls src="/opt/cursor/artifacts/login_flow.mp4"></video> first', "/repo"))
    .toBe(`See ${link("/opt/cursor/artifacts/login_flow.mp4", "login_flow.mp4")} first`);
  for (const kept of ['`<a href="/tmp/a.md">a</a>`', '<a href="https://example.com/">site</a>', '<img src="/tmp/a.png" alt="A" />']) {
    expect(tagInternalLinks(kept, "/repo")).toBe(kept);
  }
});

test("thread links open their thread", () => {
  expect(threadTarget("s1-thread://v2/local/thr_A", "env_B")).toEqual({ envId: "local", threadId: "thr_A" });
  expect(threadTarget("s1-thread://v1/thr_B", "env_B")).toEqual({ envId: "env_B", threadId: "thr_B" });
  expect(threadTarget("s1-context://v1/thread/thr_C", "env_B")).toEqual({ envId: "env_B", threadId: "thr_C" });
  expect(threadTarget("https://example.com/a", "local")).toBeNull();
  expect(threadTarget("s1-thread://v2/local", "local")).toBeNull();
});

test("fileTarget resolves workspace paths and line numbers safely", () => {
  expect(fileTarget("file:///repo/src/parser.rs#L42", "/repo")).toEqual({ path: "src/parser.rs", line: 42 });
  expect(fileTarget("/repo/src/parser.rs:18:4", "/repo")).toEqual({ path: "src/parser.rs", line: 18 });
  expect(fileTarget("./src/main.rs#L3-L9", "/repo")).toEqual({ path: "src/main.rs", line: 3 });
  expect(fileTarget("README.md", "/repo")).toEqual({ path: "README.md" });
  expect(fileTarget("../etc/passwd", "/repo")).toBeNull();
  expect(fileTarget("https://example.com/a.rs", "/repo")).toBeNull();
});

test("fileTarget keeps host paths outside the workspace that look like files", () => {
  expect(fileTarget("/home/user/work/worker/src/queue.ts:2", "/repo")).toEqual({ path: "/home/user/work/worker/src/queue.ts", line: 2 });
  expect(fileTarget("file:///Users/me/notes/plan.md", "/repo")).toEqual({ path: "/Users/me/notes/plan.md" });
  expect(fileTarget("/other/secret.txt", "/repo")).toEqual({ path: "/other/secret.txt" });
  expect(fileTarget("/other/Makefile", undefined)).toEqual({ path: "/other/Makefile" });
  expect(fileTarget("~/.claude/CLAUDE.md", "/repo")).toEqual({ path: "~/.claude/CLAUDE.md" });
  expect(fileTarget("/api/users", "/repo")).toBeNull();
  expect(fileTarget("//nas/share/a.md", "/repo")).toBeNull();
  expect(fileTarget("/Users/me/.../a.ts", "/repo")).toBeNull();
});

test("inline code that names a file becomes a file link, other code stays code", () => {
  const tagged = tagInternalLinks(
    "Retries live in `/home/user/work/worker/src/queue.ts:2`, see `src/api.ts` and `main.rs:12`. Run `npm test`, `Cargo.toml`, `v1.2.3/x` and `example.com/a.ts`.",
    "/repo",
  );
  expect(tagged).toBe(
    'Retries live in <s1link kind="file" href="%2Fhome%2Fuser%2Fwork%2Fworker%2Fsrc%2Fqueue.ts%3A2">/home/user/work/worker/src/queue.ts:2</s1link>, see <s1link kind="file" href="src%2Fapi.ts">src/api.ts</s1link> and <s1link kind="file" href="main.rs%3A12">main.rs:12</s1link>. Run `npm test`, `Cargo.toml`, `v1.2.3/x` and `example.com/a.ts`.',
  );
  expect(tagInternalLinks("Open [`src/a.ts`](src/a.ts) or `[x](./b.rs)`.", "/repo")).toBe(
    'Open <s1link kind="file" href="src%2Fa.ts">src/a.ts</s1link> or `[x](./b.rs)`.',
  );
  const external = "See [`src/a.ts`](https://example.com/src/a.ts) and ![`a.png`](https://github.com/a/b/pull/3).";
  expect(tagInternalLinks(external, "/repo")).toBe(external);
});

test("stripAnsi removes terminal escape codes and splitStructured separates and formats JSON", () => {
  expect(stripAnsi("\u001b[32mok\u001b[0m line")).toBe("ok line");
  expect(splitStructured('{"ok":true}')).toEqual({ prose: "", json: '{\n  "ok": true\n}' });
  expect(splitStructured('Log\n[skip]\n{"data":\n{"ok":true}\n}\n')).toEqual({ prose: "Log\n[skip]", json: '{\n  "data": {\n    "ok": true\n  }\n}' });
  expect(splitStructured("First\n[1]\n[2]  ")).toEqual({ prose: "First\n[1]", json: "[\n  2\n]" });
  expect(splitStructured(" \n[]\n")).toEqual({ prose: "", json: "[]" });
  expect(splitStructured("plain text\n")).toEqual({ prose: "plain text" });
  expect(splitStructured('Two matches\n\n{"results":[1]}')).toEqual({ prose: "Two matches", json: '{\n  "results": [\n    1\n  ]\n}' });
  expect(splitStructured("see [docs]\n[not json")).toEqual({ prose: "see [docs]\n[not json" });
});

test("internal links become tagged nodes outside code while external links stay markdown", () => {
  const text = [
    "See [Gemini <test>](s1-thread://v2/local/thr_A) and [parser](./src/parser.rs#L4).",
    "Docs at [site](https://example.com) and ![shot](./a.png) and `[x](./b.rs)`.",
    "```",
    "[y](./c.rs)",
    "```",
  ].join("\n");
  expect(tagInternalLinks(text, "/repo").split("\n")).toEqual([
    'See <s1link kind="thread" href="s1-thread%3A%2F%2Fv2%2Flocal%2Fthr_A">Gemini &lt;test&gt;</s1link> and <s1link kind="file" href=".%2Fsrc%2Fparser.rs%23L4">parser</s1link>.',
    "Docs at [site](https://example.com) and ![shot](./a.png) and `[x](./b.rs)`.",
    "```",
    "[y](./c.rs)",
    "```",
  ]);
});

test("pull request and issue links become tagged references, bare or labelled", () => {
  const text = "Opened https://github.com/s1codeai/s1code/pull/105 for [the fix](https://github.com/s1codeai/s1code/issues/7), see [https://github.com/a/b/pull/3](https://github.com/a/b/pull/3).";
  expect(tagInternalLinks(text, "/repo")).toBe([
    'Opened <s1link kind="pullRequest" href="https%3A%2F%2Fgithub.com%2Fs1codeai%2Fs1code%2Fpull%2F105">s1code#105</s1link>',
    ' for <s1link kind="issue" href="https%3A%2F%2Fgithub.com%2Fs1codeai%2Fs1code%2Fissues%2F7">the fix</s1link>,',
    ' see <s1link kind="pullRequest" href="https%3A%2F%2Fgithub.com%2Fa%2Fb%2Fpull%2F3">https://github.com/a/b/pull/3</s1link>.',
  ].join(""));
  expect(tagInternalLinks("`https://github.com/a/b/pull/3` and https://github.com/a/b/tree/main", "/repo"))
    .toBe("`https://github.com/a/b/pull/3` and https://github.com/a/b/tree/main");
});

test("server addresses are actionable in prose and code spans without rewriting commands or fenced samples", () => {
  const text = [
    "Visit localhost:3456/demo, then `127.0.0.1:3456/x`.",
    "运行：localhost:5173/path?lang=zh，或打开 `http://[::1]:8080/`。",
    "`curl localhost:4567` and https://localhost:7890/",
    "```sh",
    "echo localhost:8080",
    "```",
    "`localhost:70000` and [link](https://foo.invalid/localhost:9876)",
  ];
  expect(tagInternalLinks(text.join("\n"), "/repo").split("\n")).toEqual([
    "Visit <http://localhost:3456/demo>, then <http://127.0.0.1:3456/x>.",
    "运行：<http://localhost:5173/path?lang=zh>，或打开 <http://[::1]:8080/>。",
    ...text.slice(2),
  ]);
});

test("links and code in a message become references only when they point at a file, chat, pull request or issue", () => {
  const pull = "https://github.com/a/b/pull/3";
  expect(linkReference(pull, pull, "/repo")).toEqual({ kind: "pullRequest", href: pull, label: "b#3" });
  expect(linkReference(pull, "the fix", "/repo")?.label).toBe("the fix");
  expect(linkReference("./src/a.ts", "a.ts", "/repo")?.kind).toBe("file");
  expect(linkReference("https://docs.x.ai/build", "https://docs.x.ai/build", "/repo")).toBeUndefined();
  expect(codeReference("src/main.rs:12", "/repo")).toEqual({ kind: "file", href: "src/main.rs:12", label: "src/main.rs:12" });
  expect(codeReference("localhost:3000", "/repo")?.href).toBe("http://localhost:3000");
  for (const code of ["cargo test", "grok agent stdio", "_x.ai/*", "--device-auth"]) expect(codeReference(code, "/repo")).toBeUndefined();
});

test("a bare web address shows as one piece and a described link stays text that can wrap", () => {
  const { address } = webLinks();
  const url = "https://docs.x.ai/build";
  expect(address(url, url)).toBe(url);
  expect(address("http://www.x.ai", "www.x.ai")).toBe("http://www.x.ai/");
  expect(address(url, "the docs")).toBeUndefined();
  expect(address("mailto:a@b.co", "a@b.co")).toBeUndefined();
  expect(webLinks({ envId: "remote", threadId: "t" }).address("http://localhost:3000/", "the preview")).toBe("http://localhost:3000/");
});
