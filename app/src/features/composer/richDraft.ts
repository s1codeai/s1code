import type { AttachmentPosition } from "../../store/types";
import type { RichNodeJSON } from "../../ui/RichEditor";
import { markdownSpans } from "./markdownMarks";
import { safeDecode } from "../thread/paths";

export type InvocationKind = "command" | "skill";
export type Invocations = ReadonlyMap<string, InvocationKind>;

export function invocationId(kind: InvocationKind, token: string) {
  return kind + ":" + token;
}

export function invocationKind(id: string): InvocationKind | undefined {
  if (id.startsWith("skill:")) return "skill";
  if (id.startsWith("command:")) return "command";
  return undefined;
}

export type MentionAttrs = { id: string; label: string };

const THREAD_ID = "thread:";
const CONTEXT_HREF = "s1-context://v1/thread/";
export type SelectionKind = "review-comment" | "terminal" | "mention" | "result" | "browser" | "project-item";

const TOKENS = /model:([^\s/]+)\/(\S+)|!?\[([^[\]\n]{0,512})\]\(s1-context:\/\/v1\/(thread|environment|review-comment|terminal|mention|result|browser|project-item|image|file)\/([A-Za-z0-9_-]{1,128})\)|\[([^[\]\n]{1,512})\]\(\.\/([^)\s]{1,1024})\)|(?<!\S)([/$][\p{L}\p{N}_.:-]+)(?=$|[\s,，。!?！？;；])/gu;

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
  if (invocationKind(attrs.id)) return attrs.id.slice(attrs.id.indexOf(":") + 1);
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
  | { kind: "command"; text: string }
  | { kind: "skill"; text: string }
  | { kind: "model"; text: string; agentId: string; modelId: string }
  | { kind: "thread"; text: string; threadId: string; title: string }
  | { kind: "machine"; text: string; envId: string; label: string }
  | { kind: "attachment"; text: string; contextId?: string; label: string }
  | { kind: "context"; text: string; contextKind: SelectionKind; contextId: string; label: string }
  | { kind: "file"; text: string; path: string; label: string };

function protectedRanges(text: string, active: boolean) {
  if (!active || (!text.includes("`") && !text.includes("~~~") && !text.includes("]("))) return [];
  const lines = text.split("\n");
  let next = 0;
  const offsets = lines.map(line => {
    const start = next;
    next += line.length + 1;
    return start;
  });
  return markdownSpans(lines, offsets).filter(s => s.style === "code" || s.style === "fence" || s.style === "link");
}

export function messageSegments(text: string, contextOffsets?: ReadonlySet<number>, textOffset = 0, tokens?: Invocations, attachmentNames?: ReadonlySet<string>) {
  const ranges = protectedRanges(text, !!tokens || !!attachmentNames?.size);
  const out: MessageSegment[] = [];
  let cursor = 0;
  if (attachmentNames?.size) {
    for (const span of ranges) {
      if (span.style !== "code") continue;
      const label = text.slice(span.from, span.to);
      if (!attachmentNames.has(label)) continue;
      let start = span.from - 1;
      while (text[start - 1] === "`") start--;
      const end = span.to + span.from - start;
      out.push(...segments(text.slice(cursor, start), contextOffsets, textOffset + cursor, tokens, ranges));
      out.push({ kind: "attachment", text: text.slice(start, end), label });
      cursor = end;
    }
  }
  return out.concat(segments(text.slice(cursor), contextOffsets, textOffset + cursor, tokens, ranges));
}

function segments(text: string, contextOffsets: ReadonlySet<number> | undefined, textOffset: number,
  tokens: Invocations | undefined, ranges: ReturnType<typeof protectedRanges>): MessageSegment[] {
  const out: MessageSegment[] = [];
  let cursor = 0;
  for (const match of text.matchAll(TOKENS)) {
    const [matched, agentId, modelId = "", title = "", kind, contextId = "", label = "", path, token] = match;
    const literalBang = matched.startsWith("!") && kind !== "image";
    const start = match.index + Number(literalBang);
    const source = literalBang ? matched.slice(1) : matched;
    const at = textOffset + start;
    const action = token && tokens?.get(token);
    if (token && (!action || (action === "command" && at !== 0) || ranges.some(r => at >= r.from && at < r.to))) continue;
    if (kind && kind !== "thread" && kind !== "environment" && contextOffsets && !contextOffsets.has(textOffset + start)) continue;
    if (start > cursor) out.push({ kind: "text", text: text.slice(cursor, start) });
    if (action) {
      out.push({ kind: action, text: source });
    } else if (agentId) {
      out.push({ kind: "model", text: source, agentId, modelId });
    } else if (path) {
      out.push({ kind: "file", text: source, path: safeDecode(path), label });
    } else if (kind === "environment") {
      out.push({ kind: "machine", text: source, envId: contextId, label: title });
    } else if (kind === "thread") {
      out.push({ kind: "thread", text: source, threadId: contextId, title });
    } else if (kind === "image" || kind === "file") {
      out.push({ kind: "attachment", text: source, contextId, label: title });
    } else if (kind === "review-comment" || kind === "terminal" || kind === "mention" || kind === "result" || kind === "browser" || kind === "project-item") {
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
    if (segment.kind === "command" || segment.kind === "skill") {
      return { type: "mention", attrs: { id: invocationId(segment.kind, segment.text), label: segment.text } };
    }
    if (segment.kind === "file" || segment.kind === "machine" || segment.kind === "context" || segment.kind === "attachment") {
      return { type: "mention", attrs: { id: segment.text, label: segment.label } };
    }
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
  tokens?: Invocations,
): RichNodeJSON {
  const ranges = protectedRanges(text, !!tokens);
  return inlineDocument(text, positions, (slice, offset) =>
    lineNodes(segments(slice, contextOffsets, offset, tokens, ranges), modelLabel));
}

export function inlineDocument(
  text: string,
  positions: AttachmentPosition[],
  nodes: (slice: string, offset: number) => RichNodeJSON[] = (slice) => slice ? [{ type: "text", text: slice }] : [],
): RichNodeJSON {
  let offset = 0;
  let index = 0;
  return {
    type: "doc",
    content: text.split("\n").map((line) => {
      const content: RichNodeJSON[] = [];
      const end = offset + line.length;
      const append = (to: number) => {
        content.push(...nodes(text.slice(offset, to), offset));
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
