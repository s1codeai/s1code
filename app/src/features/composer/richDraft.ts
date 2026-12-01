import type { RichNodeJSON } from "../../ui/RichEditor";

export type MentionAttrs = { id: string; label: string };

const THREAD_ID = "thread:";
const CONTEXT_HREF = "s1-context://v1/thread/";
const TOKENS = /model:([^\s/]+)\/(\S+)|\[([^[\]\n]{0,512})\]\(s1-context:\/\/v1\/thread\/([A-Za-z0-9_-]{1,128})\)/g;

export function mentionId(token: string): string {
  const thread = /^\[[^[\]\n]*\]\(s1-context:\/\/v1\/thread\/([A-Za-z0-9_-]+)\)$/.exec(token);
  return thread ? `${THREAD_ID}${thread[1]}` : token;
}

export function mentionLabel(token: string, fallback: string): string {
  return /^\[([^[\]\n]*)\]\(s1-context:/.exec(token)?.[1] ?? fallback;
}

export function mentionText(attrs: MentionAttrs): string {
  if (attrs.id.startsWith(THREAD_ID)) return `[${attrs.label}](${CONTEXT_HREF}${attrs.id.slice(THREAD_ID.length)})`;
  return attrs.id;
}

function inlineText(nodes: RichNodeJSON[]): string {
  return nodes
    .map((node) => {
      if (node.type === "text") return node.text ?? "";
      if (node.type === "hardBreak") return "\n";
      if (node.type === "mention") {
        const attrs = node.attrs ?? {};
        return mentionText({ id: String(attrs.id ?? ""), label: String(attrs.label ?? "") });
      }
      return "";
    })
    .join("");
}

export function docToDraft(doc: RichNodeJSON): string {
  return (doc.content ?? []).map((block) => inlineText(block.content ?? [])).join("\n");
}

function lineNodes(line: string, modelLabel: (instanceId: string, model: string) => string): RichNodeJSON[] {
  const nodes: RichNodeJSON[] = [];
  let cursor = 0;
  for (const match of line.matchAll(TOKENS)) {
    const start = match.index ?? 0;
    if (start > cursor) nodes.push({ type: "text", text: line.slice(cursor, start) });
    const attrs: MentionAttrs = match[1]
      ? { id: match[0], label: modelLabel(match[1], match[2] ?? "") }
      : { id: `${THREAD_ID}${match[4]}`, label: match[3] ?? "" };
    nodes.push({ type: "mention", attrs });
    cursor = start + match[0].length;
  }
  if (cursor < line.length) nodes.push({ type: "text", text: line.slice(cursor) });
  return nodes;
}

export function draftToDoc(text: string, modelLabel: (instanceId: string, model: string) => string): RichNodeJSON {
  return {
    type: "doc",
    content: text.split("\n").map((line) => {
      const content = lineNodes(line, modelLabel);
      return content.length > 0 ? { type: "paragraph", content } : { type: "paragraph" };
    }),
  };
}
