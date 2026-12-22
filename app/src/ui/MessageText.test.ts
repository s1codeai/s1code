import { expect, test } from "nsh/test";
import { TextView } from "nsh/base";
import { messageDocument, type MessagePart } from "./MessageText";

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
