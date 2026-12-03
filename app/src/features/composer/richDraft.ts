import type { RichNodeJSON } from "../../ui/RichEditor";

export type MentionAttrs = { id: string; label: string };

const THREAD_ID = "thread:";
const CONTEXT_HREF = "s1-context://v1/thread/";
const TOKENS = /model:([^\s/]+)\/(\S+)|\[([^[\]\n]{0,512})\]\(s1-context:\/\/v1\/thread\/([A-Za-z0-9_-]{1,128})\)|\[([^[\]\n]{1,512})\]\(\.\/([^)\s]{1,1024})\)/g;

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

export type MessageSegment =
  | { kind: "text"; text: string }
  | { kind: "model"; text: string; agentId: string; modelId: string }
  | { kind: "thread"; text: string; threadId: string; title: string }
  | { kind: "file"; text: string; path: string; label: string };

function decodePath(path: string): string {
  try {
    return decodeURIComponent(path);
  } catch {
    return path;
  }
}

export function messageSegments(text: string): MessageSegment[] {
  const out: MessageSegment[] = [];
  let cursor = 0;
  for (const match of text.matchAll(TOKENS)) {
    const start = match.index ?? 0;
    if (start > cursor) out.push({ kind: "text", text: text.slice(cursor, start) });
    out.push(
      match[1]
        ? { kind: "model", text: match[0], agentId: match[1], modelId: match[2] ?? "" }
        : match[6]
          ? { kind: "file", text: match[0], path: decodePath(match[6]), label: match[5] ?? "" }
          : { kind: "thread", text: match[0], threadId: match[4] ?? "", title: match[3] ?? "" },
    );
    cursor = start + match[0].length;
  }
  if (cursor < text.length) out.push({ kind: "text", text: text.slice(cursor) });
  return out;
}

function lineNodes(line: string, modelLabel: (instanceId: string, model: string) => string): RichNodeJSON[] {
  return messageSegments(line).map((segment): RichNodeJSON => {
    if (segment.kind === "text" || segment.kind === "file") return { type: "text", text: segment.text };
    const attrs: MentionAttrs =
      segment.kind === "model"
        ? { id: segment.text, label: modelLabel(segment.agentId, segment.modelId) }
        : { id: `${THREAD_ID}${segment.threadId}`, label: segment.title };
    return { type: "mention", attrs };
  });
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
