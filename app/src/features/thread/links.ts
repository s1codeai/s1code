import { LOCAL } from "../../store/session";
import type { ThreadRef } from "../../store/types";
import { issueFromUrl, pullRequestFromUrl } from "../forge/targets";
import { relativePath, safeDecode } from "./paths";

export type FileLinkTarget = { path: string; line?: number };

export function threadTarget(url: string, sourceEnv: string): ThreadRef | null {
  const [scheme, rest] = url.split("://", 2);
  if (rest === undefined) return null;
  const parts = rest.split("/").map(safeDecode);
  if (scheme === "s1-thread") {
    if (parts[0] === "v1" && parts.length === 2 && parts[1]) return { envId: sourceEnv, threadId: parts[1] };
    if (parts[0] === "v2" && parts.length === 3 && parts[1] && parts[2]) return { envId: parts[1], threadId: parts[2] };
    return null;
  }
  if (scheme === "s1-context" && parts[0] === "v1" && parts[1] === "thread" && parts.length === 3 && parts[2]) {
    return { envId: sourceEnv, threadId: parts[2] };
  }
  return null;
}

function parseLine(raw: string): number | undefined {
  const match = raw.match(/^L?(\d+)(?:-L?\d+)?$/i);
  if (!match) return undefined;
  const value = Number(match[1]);
  return Number.isInteger(value) && value > 0 ? value : undefined;
}

export function fileTarget(url: string, root: string | undefined): FileLinkTarget | null {
  const trimmed = url.trim();
  if (!trimmed) return null;
  let candidate = trimmed;
  if (candidate.startsWith("file://")) {
    candidate = candidate.slice("file://".length);
    try {
      candidate = decodeURIComponent(candidate);
    } catch {
      return null;
    }
  } else if (/^[a-z][a-z0-9+.-]*:/i.test(candidate)) {
    return null;
  }

  let line: number | undefined;
  const hashIndex = candidate.indexOf("#");
  if (hashIndex >= 0) {
    line = parseLine(candidate.slice(hashIndex + 1));
    candidate = candidate.slice(0, hashIndex);
  }
  const colonMatch = candidate.match(/^(.*?):(\d+)(?::\d+)?$/);
  if (colonMatch && colonMatch[1]) {
    candidate = colonMatch[1];
    line ??= Number(colonMatch[2]);
  }
  if (!candidate) return null;

  if (candidate.startsWith("/")) {
    if (!root) return null;
    const base = root.endsWith("/") ? root : `${root}/`;
    if (!candidate.startsWith(base)) return null;
    candidate = relativePath(candidate, root);
  } else if (candidate.startsWith("./")) {
    candidate = candidate.slice(2);
  }

  const normalized = candidate.replace(/\\/g, "/");
  if (!normalized || normalized.startsWith("/") || normalized.split("/").some((part) => part === "..")) {
    return null;
  }
  return line ? { path: normalized, line } : { path: normalized };
}

export type LinkKind = "thread" | "file" | "pullRequest" | "issue";

export const LINK_TAG = "s1link";

const LINK = /\[([^[\]\n]{1,512})\]\(<?([^()\s<>]+)>?\)|<?(https?:\/\/[\w.-]+\/[\w.-]+\/[\w.-]+\/(?:pull|issues)\/[1-9]\d*)\/?>?/g;
const FENCE = /^\s{0,3}(`{3,}|~{3,})/;

function escapeHtml(text: string): string {
  return text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

function linkKind(url: string, root: string | undefined): LinkKind | null {
  if (threadTarget(url, LOCAL)) return "thread";
  if (pullRequestFromUrl(url)) return "pullRequest";
  if (issueFromUrl(url)) return "issue";
  if (/^[a-z][a-z0-9+.-]*:/i.test(url) && !url.startsWith("file://")) return null;
  return fileTarget(url, root) ? "file" : null;
}

export function forgeLabel(url: string): string | undefined {
  const reference = pullRequestFromUrl(url) ?? issueFromUrl(url);
  return reference ? `${reference.repository.split("/").at(-1) ?? reference.repository}#${reference.number}` : undefined;
}

function tagLinks(text: string, root: string | undefined): string {
  return text.replace(LINK, (match: string, label: string | undefined, url: string | undefined, bare: string | undefined, offset: number, whole: string) => {
    const href = url ?? bare;
    if (!href || whole[offset - 1] === "!") return match;
    const kind = linkKind(href, root);
    const text = label ?? forgeLabel(href);
    if (!kind || !text) return match;
    return `<${LINK_TAG} kind="${kind}" href="${encodeURIComponent(href)}">${escapeHtml(text)}</${LINK_TAG}>`;
  });
}

const mayHaveLink = (text: string) => text.includes("](") || text.includes("http");

function tagLines(markdown: string, root: string | undefined, fence: string | null) {
  const text = markdown
    .split("\n")
    .map((line) => {
      const marker = FENCE.exec(line)?.[1];
      if (marker) {
        if (fence === null) fence = marker;
        else if (marker[0] === fence[0] && marker.length >= fence.length) fence = null;
        return line;
      }
      if (fence !== null || !mayHaveLink(line)) return line;
      return line
        .split(/(`+[^`]*`+)/)
        .map((part, index) => (index % 2 === 1 ? part : tagLinks(part, root)))
        .join("");
    })
    .join("\n");
  return { text, fence };
}

export function createLinkTagger() {
  let prefix: { source: string; root: string | undefined; text: string; fence: string | null } | undefined;
  return (markdown: string, root: string | undefined, streaming = false) => {
    if (!streaming || (prefix && (prefix.root !== root || !markdown.startsWith(prefix.source)))) prefix = undefined;
    if (!mayHaveLink(markdown)) return markdown;
    if (!streaming) return tagLines(markdown, root, null).text;
    const start = prefix?.source.length ?? 0;
    const end = markdown.lastIndexOf("\n") + 1;
    if (end > start) {
      const block = tagLines(markdown.slice(start, end), root, prefix?.fence ?? null);
      prefix = { source: markdown.slice(0, end), root, text: (prefix?.text ?? "") + block.text, fence: block.fence };
    }
    const tail = markdown.slice(end);
    return (prefix?.text ?? "") + (mayHaveLink(tail) ? tagLines(tail, root, prefix?.fence ?? null).text : tail);
  };
}
