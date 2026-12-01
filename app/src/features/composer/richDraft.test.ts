import { expect, test } from "nsh/test";
import { docToDraft, draftToDoc, mentionId, mentionText } from "./richDraft";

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
