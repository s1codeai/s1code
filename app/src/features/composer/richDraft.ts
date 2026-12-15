import type { AttachmentPosition } from "../../store/types";
import type { RichNodeJSON } from "../../ui/RichEditor";
import { safeDecode } from "../thread/paths";

export type MentionAttrs = { id: string; label: string };

const THREAD_ID = "thread:";
const CONTEXT_HREF = "s1-context://v1/thread/";
export type SelectionKind = "review-comment" | "terminal" | "mention";

const TOKENS = /model:([^\s/]+)\/(\S+)|\[([^[\]\n]{0,512})\]\(s1-context:\/\/v1\/(thread|review-comment|terminal|mention)\/([A-Za-z0-9_-]{1,128})\)|\[([^[\]\n]{1,512})\]\(\.\/([^)\s]{1,1024})\)/g;

export function mentionId(token: string): string {
  const thread = /^\[[^[\]\n]*\]\(s1-context:\/\/v1\/thread\/([A-Za-z0-9_-]+)\)$/.exec(token);
  return thread ? `${THREAD_ID}${thread[1]}` : token;
}

export function mentionLabel(token: string, fallback: string): string {
  return /^\[([^[\]\n]*)\]\(s1-context:/.exec(token)?.[1] ?? fallback;
}

export const threadToken = (label: string, threadId: string) => `[${label}](${CONTEXT_HREF}${threadId})`;

export function mentionText(attrs: MentionAttrs): string {
  if (attrs.id.startsWith(THREAD_ID)) return threadToken(attrs.label, attrs.id.slice(THREAD_ID.length));
  return attrs.id;
}

export function editorDraft(doc: RichNodeJSON) {
  const positions: AttachmentPosition[] = [];
  let text = "";
  for (const [index, block] of (doc.content ?? []).entries()) {
    if (index > 0) text += "\n";
    for (const node of block.content ?? []) {
      const attrs = node.attrs ?? {};
      if (node.type === "text") text += node.text ?? "";
      if (node.type === "hardBreak") text += "\n";
      if (node.type === "mention") text += mentionText({ id: String(attrs.id ?? ""), label: String(attrs.label ?? "") });
      if (node.type === "attachment") positions.push({ id: String(attrs.id), offset: text.length });
    }
  }
  return { text, positions };
}

export function docToDraft(doc: RichNodeJSON): string {
  return editorDraft(doc).text;
}

export type MessageSegment =
  | { kind: "text"; text: string }
  | { kind: "model"; text: string; agentId: string; modelId: string }
  | { kind: "thread"; text: string; threadId: string; title: string }
  | { kind: "context"; text: string; contextKind: SelectionKind; contextId: string; label: string }
  | { kind: "file"; text: string; path: string; label: string };

export function messageSegments(text: string, contextOffsets?: ReadonlySet<number>, textOffset = 0): MessageSegment[] {
  const out: MessageSegment[] = [];
  let cursor = 0;
  for (const match of text.matchAll(TOKENS)) {
    const start = match.index;
    const [source, agentId, modelId = "", title = "", kind, contextId = "", label = "", path] = match;
    if (kind && kind !== "thread" && contextOffsets && !contextOffsets.has(textOffset + start)) continue;
    if (start > cursor) out.push({ kind: "text", text: text.slice(cursor, start) });
    if (agentId) {
      out.push({ kind: "model", text: source, agentId, modelId });
    } else if (path) {
      out.push({ kind: "file", text: source, path: safeDecode(path), label });
    } else if (kind === "thread") {
      out.push({ kind: "thread", text: source, threadId: contextId, title });
    } else if (kind === "review-comment" || kind === "terminal" || kind === "mention") {
      out.push({ kind: "context", text: source, contextKind: kind, contextId, label: title });
    }
    cursor = start + source.length;
  }
  if (cursor < text.length) out.push({ kind: "text", text: text.slice(cursor) });
  return out;
}

function textNodes(text: string): RichNodeJSON[] {
  const nodes: RichNodeJSON[] = [];
  let cursor = 0;
  for (const match of text.matchAll(/\[#([1-9]\d*)\]\(https?:\/\/[\w.-]+\/[\w.-]+\/[\w.-]+\/pull\/\1\)/g)) {
    if (match.index > cursor) nodes.push({ type: "text", text: text.slice(cursor, match.index) });
    nodes.push({ type: "mention", attrs: { id: match[0], label: `#${match[1]}` } });
    cursor = match.index + match[0].length;
  }
  if (cursor < text.length) nodes.push({ type: "text", text: text.slice(cursor) });
  return nodes;
}

function lineNodes(segments: MessageSegment[], modelLabel: (instanceId: string, model: string) => string): RichNodeJSON[] {
  return segments.flatMap((segment): RichNodeJSON | RichNodeJSON[] => {
    if (segment.kind === "text") return textNodes(segment.text);
    if (segment.kind === "file" || segment.kind === "context") return { type: "mention", attrs: { id: segment.text, label: segment.label } };
    const attrs: MentionAttrs =
      segment.kind === "model"
        ? { id: segment.text, label: modelLabel(segment.agentId, segment.modelId) }
        : { id: `${THREAD_ID}${segment.threadId}`, label: segment.title };
    return { type: "mention", attrs };
  });
}

export function attachmentNode(id: string): RichNodeJSON {
  return { type: "attachment", attrs: { id } };
}

export function draftToDoc(
  text: string,
  modelLabel: (instanceId: string, model: string) => string,
  contextOffsets?: ReadonlySet<number>,
  positions: AttachmentPosition[] = [],
): RichNodeJSON {
  let offset = 0;
  let index = 0;
  return {
    type: "doc",
    content: text.split("\n").map((line) => {
      const content: RichNodeJSON[] = [];
      const end = offset + line.length;
      const append = (to: number) => {
        content.push(...lineNodes(messageSegments(text.slice(offset, to), contextOffsets, offset), modelLabel));
        offset = to;
      };
      while (index < positions.length) {
        const item = positions[index];
        if (!item || item.offset > end) break;
        append(Math.max(offset, item.offset));
        content.push(attachmentNode(item.id));
        index++;
      }
      append(end);
      offset++;
      return content.length > 0 ? { type: "paragraph", content } : { type: "paragraph" };
    }),
  };
}
