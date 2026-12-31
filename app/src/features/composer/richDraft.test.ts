import { expect, test } from "nsh/test";
import { editorDraft, docToDraft, draftToDoc, inlineDocument, mentionId, mentionText, messageSegments } from "./richDraft";

const label = (instanceId: string, model: string) => `${instanceId}:${model}`;

test("drafts round-trip through the editor document", () => {
  const draft = "Ask model:claude/claude-opus-5-5 about [Fix login](s1-context://v1/thread/thr_A)\nthen report";
  const doc = draftToDoc(draft, label);
  expect(doc.content?.[0]?.content?.[1]).toEqual({ type: "mention", attrs: { id: "model:claude/claude-opus-5-5", label: "claude:claude-opus-5-5" } });
  expect(doc.content?.[0]?.content?.[3]).toEqual({ type: "mention", attrs: { id: "thread:thr_A", label: "Fix login" } });
  expect(docToDraft(doc)).toBe(draft);
  expect(docToDraft(draftToDoc("", label))).toBe("");
});

test("mentions serialize to the tokens agents read", () => {
  expect(mentionText({ id: "thread:thr_B", label: "Deploy" })).toBe("[Deploy](s1-context://v1/thread/thr_B)");
  expect(mentionText({ id: "model:codex/gpt-6-astra", label: "GPT-6 Astra" })).toBe("model:codex/gpt-6-astra");
  expect(mentionId("[Deploy](s1-context://v1/thread/thr_B)")).toBe("thread:thr_B");
  expect(mentionId("model:codex/gpt-6-astra")).toBe("model:codex/gpt-6-astra");
});

test("hard breaks become newlines", () => {
  expect(docToDraft({ type: "doc", content: [{ type: "paragraph", content: [{ type: "text", text: "a" }, { type: "hardBreak" }, { type: "text", text: "b" }] }] })).toBe("a\nb");
});

test("sent messages split into text and mention segments that rejoin to the original", () => {
  const text = "Ask model:claude/opus about [Fix login](s1-context://v1/thread/thr_A).\nThen model:codex/gpt-6.2-sol";
  const segments = messageSegments(text);
  expect(segments).toEqual([
    { kind: "text", text: "Ask " },
    { kind: "model", text: "model:claude/opus", agentId: "claude", modelId: "opus" },
    { kind: "text", text: " about " },
    { kind: "thread", text: "[Fix login](s1-context://v1/thread/thr_A)", threadId: "thr_A", title: "Fix login" },
    { kind: "text", text: ".\nThen " },
    { kind: "model", text: "model:codex/gpt-6.2-sol", agentId: "codex", modelId: "gpt-6.2-sol" },
  ]);
  expect(segments.map((segment) => segment.text).join("")).toBe(text);
  expect(messageSegments("see [a (b).ts](./src/a%20%28b%29.ts) now")[1]).toEqual({
    kind: "file",
    text: "[a (b).ts](./src/a%20%28b%29.ts)",
    path: "src/a (b).ts",
    label: "a (b).ts",
  });
  expect(messageSegments("plain text")).toEqual([{ kind: "text", text: "plain text" }]);
  expect(messageSegments("")).toEqual([]);
});

test("selection chips are atomic and round-trip without changing their links", () => {
  const chip = "[parser.rs L2 to L4](s1-context://v1/review-comment/review-comment_parser)";
  const draft = `Explain ${chip} please`;
  const doc = draftToDoc(draft, label);
  expect(doc.content?.[0]?.content?.[1]).toEqual({
    type: "mention",
    attrs: { id: chip, label: "parser.rs L2 to L4" },
  });
  expect(docToDraft(doc)).toBe(draft);
  expect(messageSegments(`${chip} ${chip}`, new Set([chip.length + 1]))[0]).toEqual({ kind: "text", text: `${chip} ` });
});

test("only bound attachment links consume the image prefix and the label is separate from the id", () => {
  const image = "![shot.png](s1-context://v1/image/image_1)";
  const file = "[notes.md](s1-context://v1/file/file_2)";
  const text = `🎨 ${image} ${file} and \`${image}\``;
  const offsets = new Set([text.indexOf(image), text.indexOf(file)]);
  expect(messageSegments(text, offsets)).toEqual([
    { kind: "text", text: "🎨 " },
    { kind: "attachment", text: image, contextId: "image_1", label: "shot.png" },
    { kind: "text", text: " " },
    { kind: "attachment", text: file, contextId: "file_2", label: "notes.md" },
    { kind: "text", text: ` and \`${image}\`` },
  ]);
});

test("legacy attachment names match complete inline code spans only in the owning message", () => {
  const text = "See `notes.md` and ``shot 1.png`` but `NOTES.md` or `a/notes.md`\n~~~\n`notes.md`\n~~~";
  const files = new Set(["notes.md", "shot 1.png"]);
  const restored = messageSegments(text, new Set(), 0, undefined, files);
  expect(restored.filter(part => part.kind === "attachment").map(part => part.text)).toEqual(["`notes.md`", "``shot 1.png``"]);
  expect(restored.map(part => part.text).join("")).toBe(text);
  expect(messageSegments(text, new Set())).toEqual([{ kind: "text", text }]);
});

test("a PR handoff is a removable mention carrying the exact GitHub link", () => {
  const token = "[#9](https://github.com/example/repo/pull/9)";
  const doc = draftToDoc(token, label);
  expect(doc.content?.[0]?.content?.[0]).toEqual({ type: "mention", attrs: { id: token, label: "#9" } });
  expect(docToDraft(doc)).toBe(token);
  expect(docToDraft(draftToDoc("ordinary [docs](https://example.org)", label))).toBe("ordinary [docs](https://example.org)");
});

test("file names render as chips and attachment offsets survive multi-line edits without entering the prompt", () => {
  const text = "See [a (b).ts](./src/a%20%28b%29.ts)\n📷 here";
  const offset = text.indexOf(" here");
  const doc = draftToDoc(text, label, undefined, [{ id: "photo", offset }, { id: "notes", offset }]);
  expect(doc.content?.[0]?.content?.[1]).toEqual({ type: "mention", attrs: { id: "[a (b).ts](./src/a%20%28b%29.ts)", label: "a (b).ts" } });
  expect(doc.content?.[1]?.content).toEqual([
    { type: "text", text: "📷" },
    { type: "attachment", attrs: { id: "photo" } },
    { type: "attachment", attrs: { id: "notes" } },
    { type: "text", text: " here" },
  ]);
  expect(docToDraft(doc)).toBe(text);
  expect(editorDraft(doc).positions).toEqual([{ id: "photo", offset }, { id: "notes", offset }]);
});

test("quoted results keep their order and typed examples are left alone", () => {
  const first = "[Code](s1-context://v1/result/result_a)";
  const second = "[Table](s1-context://v1/result/result_b)";
  const text = `🍊 ${first} ${second} and ${first}`;
  const offsets = new Set([text.indexOf(first), text.indexOf(second)]);
  const doc = draftToDoc(text, label, offsets);
  expect(doc.content?.[0]?.content?.filter(node => node.type === "mention").map(node => node.attrs?.id)).toEqual([first, second]);
  expect(docToDraft(doc)).toBe(text);
  expect(messageSegments(text, offsets).at(-1)).toEqual({ kind: "text", text: ` and ${first}` });
});

test("only catalog invocations become chips, preserving commands, skills and literal examples", () => {
  const tokens = new Map<string, "command" | "skill">([["/compact", "command"], ["/review", "skill"], ["$inspect", "skill"]]);
  const draft = "/compact with /review $inspect\nKeep /compact /tmp/review `/review` and /unknown\n~~~\n$inspect\n~~~";
  const doc = draftToDoc(draft, label, undefined, [], tokens);
  expect(docToDraft(doc)).toBe(draft);
  const chips = doc.content?.flatMap(block => block.content?.filter(node => node.type === "mention").map(node => node.attrs?.id) ?? []);
  expect(chips).toEqual(["command:/compact", "skill:/review", "skill:$inspect"]);
  const sent = messageSegments(draft, undefined, 0, tokens);
  expect(sent.filter(s => s.kind === "skill" || s.kind === "command").map(s => s.text)).toEqual(["/compact", "/review", "$inspect"]);
  expect(sent.map(s => s.text).join("")).toBe(draft);
});

test("annotation chips round-trip at the caret without treating typed examples as mentions", () => {
  const text = "图🎨[a](./a)\n$plan";
  const positions = [{ id: "1", offset: 3 }, { id: "3", offset: 3 }, { id: "2", offset: text.length }];
  const doc = inlineDocument(text, positions);
  expect(doc.content?.[0]?.content?.map(node => node.type)).toEqual(["text", "attachment", "attachment", "text"]);
  expect(editorDraft(doc)).toEqual({ text, positions });
});

test("something of a project travels as one chip only when the draft holds it", () => {
  const chip = "[Startup is fast](s1-context://v1/project-item/project-item_ab12)";
  const text = `About ${chip} again`;
  expect(messageSegments(text, new Set([6]))[1]).toEqual({ kind: "context", text: chip, contextKind: "project-item", contextId: "project-item_ab12", label: "Startup is fast" });
  expect(messageSegments(text, new Set())).toEqual([{ kind: "text", text }]);
  expect(docToDraft(draftToDoc(text, label, new Set([6])))).toBe(text);
});
