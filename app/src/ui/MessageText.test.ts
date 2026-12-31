import { expect, test } from "nsh/test";
import { TextView } from "nsh/base";
import { HOST_LINK, routeLinks } from "./MessageLinks";
import { messageDocument, referDocument, type MessagePart } from "./MessageText";

const chip = (copyText: string): MessagePart => ({ kind: "custom", copyText, render: () => null });
const text = (value: string): MessagePart => ({ kind: "text", text: value });

test("a message keeps its headings, lists and code around the chips in it", () => {
  const { blocks } = messageDocument([
    text("# Plan for "), chip("shot.png"), text("\n1. open "), chip("app.ts"), text("\n2. fix **"), chip("note"), text("**\n\n```\nrun "), chip("task.sh"), text("\n```"),
  ]);
  expect(blocks.map((block) => block.type)).toEqual(["heading", "list", "codeBlock"]);
  const [heading, list, code] = blocks;
  expect(heading?.type === "heading" && heading.content).toEqual([
    { type: "text", text: "Plan for " }, { type: "custom", name: "mention", attributes: { index: "1" }, text: "shot.png" },
  ]);
  expect(list?.type === "list" && list.items.length).toBe(2);
  expect(list?.type === "list" && TextView.plainText({ blocks: list.items.flatMap((item) => item.children) })).toContain("open app.ts");
  expect(code?.type === "codeBlock" && code.code).toBe("run task.sh");
});

test("chips stay in order on a line of their own and next to each other", () => {
  const { blocks } = messageDocument([chip("a"), chip("b"), text(" then\n"), chip("c")]);
  expect(blocks.length).toBe(1);
  const [only] = blocks;
  expect(only?.type === "paragraph" && only.content.map((item) => item.type)).toEqual(["custom", "custom", "text", "break", "custom"]);
});

test("a routed link becomes one piece that keeps its whole text, and other links stay as they are", () => {
  const doc = routeLinks(messageDocument([text("See https://x.ai/cli, [the **docs**](https://x.ai/docs) and [mail](mailto:a@b.co)")]), {
    address: (url) => url.startsWith("https:") ? url : undefined,
    render: () => null, items: () => [], choose: () => {},
  });
  const [only] = doc.blocks;
  expect(only?.type === "paragraph" && only.content.filter((item) => item.type !== "text")).toEqual([
    { type: "custom", name: HOST_LINK, text: "https://x.ai/cli", attributes: { url: "https://x.ai/cli" } },
    { type: "custom", name: HOST_LINK, text: "the docs", attributes: { url: "https://x.ai/docs" } },
    { type: "link", url: "mailto:a@b.co", content: [{ type: "text", text: "mail" }] },
  ]);
});

test("references replace the links and code they name and leave the rest of the message alone", () => {
  const doc = referDocument(messageDocument([text("Read `a.ts`, `cargo test`, `localhost:1` and https://x.ai")]), {
    link: () => undefined,
    code: (code) => {
      if (code === "a.ts") return { kind: "file", href: "a b.ts", label: code };
      return code === "localhost:1" ? { kind: "web", href: "http://localhost:1", label: code } : undefined;
    },
  });
  const [only] = doc.blocks;
  expect(only?.type === "paragraph" && only.content.filter((item) => item.type !== "text")).toEqual([
    { type: "custom", name: "reference", text: "a.ts", attributes: { kind: "file", href: "a%20b.ts" } },
    { type: "code", code: "cargo test" },
    { type: "link", url: "http://localhost:1", content: [{ type: "text", text: "localhost:1" }] },
    { type: "link", url: "https://x.ai", content: [{ type: "text", text: "https://x.ai" }] },
  ]);
});
