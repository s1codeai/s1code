import { partitionPoint } from "../../lib/collections";
import { isHostPath, LOCAL } from "../../store/session";
import type { ThreadRef } from "../../store/types";
import type { MessageReference } from "../../ui/MessageText";
import { issueFromUrl, pullRequestFromUrl } from "../forge/targets";
import { baseName, relativePath, safeDecode } from "./paths";

export type FileLinkTarget = { path: string; line?: number };

export function contextThread(id: string, sourceEnv: string): ThreadRef {
  const match = /^([0-9a-f-]{36})_(thr_[A-Za-z0-9_-]+)$/i.exec(id);
  return match?.[1] && match[2] ? { envId: match[1], threadId: match[2] } : { envId: sourceEnv, threadId: id };
}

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
    return contextThread(parts[2], sourceEnv);
  }
  return null;
}

function parseLine(raw: string): number | undefined {
  const match = raw.match(/^L?(\d+)(?:-L?\d+)?$/i);
  if (!match) return undefined;
  const value = Number(match[1]);
  return Number.isInteger(value) && value > 0 ? value : undefined;
}

const POSIX_FILE_ROOTS = /^\/(?:Users|home|tmp|var|etc|opt|mnt|Volumes|private|root|usr|bin|sbin|lib|lib64|srv|dev|proc|sys|run|boot|media|workspace|workspaces)\//;
const EXTENSIONLESS_FILES = new Set([
  "Makefile", "makefile", "GNUmakefile", "Dockerfile", "Containerfile", "Justfile", "justfile", "Rakefile", "Gemfile",
  "Procfile", "Brewfile", "Caddyfile", "Vagrantfile", "Jenkinsfile", "Podfile", "Fastfile", "BUILD", "WORKSPACE", "LICENSE",
  "LICENCE", "COPYING", "NOTICE", "AUTHORS", "CONTRIBUTORS", "CHANGELOG", "README", "CODEOWNERS",
]);
const FILE_EXTENSION = /\.[A-Za-z0-9_-]+$/;
const ELIDED_SEGMENT = /(?:^|[\\/])(?:\.{3,}|…)(?:[\\/]|$)/;

function hasScheme(text: string): boolean {
  const rest = /^[a-z][a-z0-9+.-]*:(.*)$/i.exec(text)?.[1];
  return rest !== undefined && (rest.startsWith("//") || !/^\d+(?::\d+|-\d+)?$/.test(rest));
}

function looksLikeHostFile(path: string, positioned: boolean): boolean {
  if (path.startsWith("~/") || POSIX_FILE_ROOTS.test(path) || positioned) return true;
  const name = path.slice(path.lastIndexOf("/") + 1);
  return EXTENSIONLESS_FILES.has(name) || FILE_EXTENSION.test(name.trimEnd());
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
  } else if (hasScheme(candidate)) {
    return null;
  }

  let line: number | undefined;
  const hashIndex = candidate.indexOf("#");
  if (hashIndex >= 0) {
    line = parseLine(candidate.slice(hashIndex + 1));
    candidate = candidate.slice(0, hashIndex);
  }
  const colonMatch = candidate.match(/^(.*?):(\d+)(?::\d+|-\d+)?$/);
  const positioned = line !== undefined || Boolean(colonMatch?.[1]);
  if (colonMatch && colonMatch[1]) {
    candidate = colonMatch[1];
    line ??= Number(colonMatch[2]);
  }
  if (!candidate || ELIDED_SEGMENT.test(candidate)) return null;

  const base = root && (root.endsWith("/") ? root : `${root}/`);
  if (isHostPath(candidate) && !(base && candidate.startsWith(base))) {
    if (candidate.startsWith("//") || !looksLikeHostFile(candidate, positioned)) return null;
    return line ? { path: candidate, line } : { path: candidate };
  }
  if (candidate.startsWith("/")) {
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

const INLINE_POSITION = /(?::\d+(?::\d+|-\d+)?|#L\d+(?:C\d+|-L?\d+)?)$/i;
const ROOT_ONLY = /^(?:~\/|\.{1,2}\/|\/)$/;
const EXPLICIT_PATH = /^(?:~\/|\.{1,2}\/|\/)/;
const VERSION_SUFFIX = /\d\.\d[^.]*$/;
const ANY_EXTENSION = /\.[^./\\]+$/;
const NUMERIC_DOTTED = /^\d+(?:\.\d+)+$/;
const SPACED_BODY = /^(?:[\p{L}\p{M}\p{N}._$+@()[\]-]+(?: +(?!-+\p{L})[\p{L}\p{M}\p{N}._$+@()[\]-]+)*(?:\/|$))+$/u;
const GENERIC_TLDS = new Set([
  "com", "net", "org", "io", "dev", "app", "ai", "co", "edu", "gov", "mil", "info", "biz", "xyz", "me", "tv", "gg", "chat",
  "cloud", "site", "online", "tech", "store", "link",
]);
const COUNTRY_TLDS = new Set([
  "uk", "de", "fr", "nl", "se", "no", "fi", "dk", "pl", "ch", "at", "be", "es", "it", "pt", "eu", "us", "ca", "au", "nz", "jp",
  "kr", "cn", "br", "ru", "mx", "ie", "cz", "tr", "sg", "hk",
]);

function looksLikeHostname(segment: string, positioned: boolean): boolean {
  if (segment.startsWith(".")) return false;
  const lowered = segment.toLowerCase();
  if (lowered === "localhost" || NUMERIC_DOTTED.test(segment)) return true;
  const labels = lowered.split(".");
  const last = labels.at(-1);
  if (labels.length < 2 || last === undefined) return false;
  return GENERIC_TLDS.has(last) || (!positioned && COUNTRY_TLDS.has(last));
}

function isSpacedHostFile(text: string): boolean {
  const root = /^(?:\/|~\/)/.exec(text)?.[0];
  if (root === undefined) return false;
  const body = text.slice(root.length).replace(INLINE_POSITION, "");
  if (!SPACED_BODY.test(body)) return false;
  const firstSpace = body.indexOf(" ");
  const folders = body.slice(0, firstSpace).split("/").slice(0, -1);
  if (folders.some((folder) => folder === "bin" || folder === "sbin")) return false;
  const spaceInFolder = body.slice(firstSpace).includes("/");
  if (!spaceInFolder && root === "/" && !/^(?:Users|home)\//.test(body)) return false;
  if (body.endsWith("/")) return true;
  const name = body.split("/").at(-1) ?? "";
  return FILE_EXTENSION.test(name) || EXTENSIONLESS_FILES.has(name);
}

export function inlineCodeFilePath(code: string): string | null {
  const trimmed = code.trim();
  if (!trimmed || trimmed.includes("`") || /[<>]/.test(trimmed)) return null;
  if (/\s/.test(trimmed) && !isSpacedHostFile(trimmed)) return null;
  if (/^~?\\\$\d/.test(trimmed)) return null;
  const candidate = trimmed.replaceAll("\\", "/");
  const positioned = INLINE_POSITION.test(candidate);
  const path = candidate.replace(INLINE_POSITION, "");
  if (/[#?]/.test(path)) return null;
  if (!positioned && !candidate.includes("/")) return null;
  if (ELIDED_SEGMENT.test(path) || ROOT_ONLY.test(path)) return null;
  if (EXPLICIT_PATH.test(candidate)) return candidate;
  if (path.endsWith("/") || /[&',!#%?]/.test(safeDecode(path))) return null;
  if (looksLikeHostname(path.split("/")[0] ?? path, positioned)) return null;
  const name = path.split("/").at(-1) ?? "";
  if (VERSION_SUFFIX.test(name)) return null;
  if (!FILE_EXTENSION.test(name)) {
    if (!positioned) return EXTENSIONLESS_FILES.has(name) ? candidate : null;
    if (path.includes("/") && !ANY_EXTENSION.test(name) && !EXTENSIONLESS_FILES.has(name)) return null;
  }
  return candidate;
}

export type LinkKind = "thread" | "file" | "pullRequest" | "issue";

export const LINK_TAG = "s1link";

const LINK = /\[([^[\]\n]{1,512})\]\(<?([^()\s<>]+)>?\)|<?(https?:\/\/[\w.-]+\/[\w.-]+\/[\w.-]+\/(?:pull|issues)\/[1-9]\d*)\/?>?|<(?:a|video)\s(?:[^>]*?\s)?(?:href|src)="([^"\n]+)"[^>]*>(?:([^<\n]*)<\/(?:a|video)>)?/g;
const FENCE = /^\s{0,3}(`{3,}|~{3,})/;
const CODE_SPAN = /`+[^`]*`+/g;

const SERVER = /(?:[\w-]+\.)*localhost:\d{1,5}|(?:127\.\d+\.\d+\.\d+|0\.0\.0\.0|\[::1\]):\d{1,5}/i;
const ENDPOINT = new RegExp(`^(?:https?://)?(?:${SERVER.source})(?:[/?#][^\\s<>\x60]*)?$`, "i");
const BARE_SERVER = new RegExp(`(?<![\\w./@-])(?:${SERVER.source})(?!\\d)`, "i");
const IN_TEXT = new RegExp(`${CODE_SPAN.source}|${BARE_SERVER.source}(?:[/?#][^\\s<>"'\x60，。；！？”）]*)?`, "gi");
const OUTPUT = new RegExp(`\\bhttps?://[^\\s<>"'\x60\\u0000-\\u001f]+|${BARE_SERVER.source}(?:[/?#][^\\s<>"'\x60]*)?`, "gi");

export function localAddress(text: string) {
  if (!ENDPOINT.test(text)) return null;
  const address = /^https?:/i.test(text) ? text : `http://${text}`;
  try {
    return new URL(address).hostname ? address : null;
  } catch {
    return null;
  }
}

function trimEnd(text: string) {
  return text.replace(/[.,;!?，。；！？”）)\]}]+$/, "");
}

export function* webAddresses(text: string) {
  for (const match of text.matchAll(OUTPUT)) {
    const address = trimEnd(match[0]);
    yield localAddress(address) ?? address;
  }
}

function escapeHtml(text: string): string {
  return text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

function linkKind(url: string, root: string | undefined): LinkKind | null {
  if (threadTarget(url, LOCAL)) return "thread";
  if (pullRequestFromUrl(url)) return "pullRequest";
  if (issueFromUrl(url)) return "issue";
  if (hasScheme(url) && !url.startsWith("file://")) return null;
  return fileTarget(url, root) ? "file" : null;
}

export function forgeLabel(url: string): string | undefined {
  const reference = pullRequestFromUrl(url) ?? issueFromUrl(url);
  return reference ? `${reference.repository.split("/").at(-1) ?? reference.repository}#${reference.number}` : undefined;
}

function tagLink(match: RegExpExecArray, root: string | undefined): string | null {
  const [, label, url, bare, file, caption] = match;
  const href = url ?? bare ?? file;
  if (!href) return null;
  const kind = linkKind(href, root);
  if (file && kind !== "file") return null;
  const text = file ? caption?.trim() || baseName(file) : label?.replace(/`+/g, "") ?? forgeLabel(href);
  if (!kind || !text) return null;
  return `<${LINK_TAG} kind="${kind}" href="${encodeURIComponent(href)}">${escapeHtml(text)}</${LINK_TAG}>`;
}

function tagCode(text: string, root: string | undefined): string {
  return text.replace(IN_TEXT, (span: string) => {
    const quoted = span.startsWith("`");
    const code = quoted ? span.replace(/^`+|`+$/g, "") : trimEnd(span);
    const address = localAddress(code);
    if (address) return `<${address}>${quoted ? "" : span.slice(code.length)}`;
    if (!quoted) return span;
    const path = inlineCodeFilePath(code);
    if (!path || !fileTarget(path, root)) return span;
    return `<${LINK_TAG} kind="file" href="${encodeURIComponent(path)}">${escapeHtml(path)}</${LINK_TAG}>`;
  });
}

function tagLine(line: string, root: string | undefined): string {
  const spans = [...line.matchAll(CODE_SPAN)].map((span) => [span.index, span.index + span[0].length] as const);
  const insideCode = (at: number) => {
    const span = spans[partitionPoint(spans, ([, end]) => end <= at)];
    return span !== undefined && span[0] < at;
  };
  const pattern = new RegExp(LINK.source, "g");
  let result = "";
  let from = 0;
  for (let match = pattern.exec(line); match; match = pattern.exec(line)) {
    const end = match.index + match[0].length;
    if (insideCode(match.index) || insideCode(end)) {
      pattern.lastIndex = match.index + 1;
      continue;
    }
    const tagged = line[match.index - 1] === "!" ? null : tagLink(match, root);
    result += tagCode(line.slice(from, match.index), root) + (tagged ?? match[0]);
    from = end;
  }
  return result + tagCode(line.slice(from), root);
}

const mayHaveLink = (text: string) => text.includes("](") || text.includes("</") || text.includes("http") || text.includes("`") || (text.includes(":") && BARE_SERVER.test(text));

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
      return tagLine(line, root);
    })
    .join("\n");
  return { text, fence };
}

export function linkReference(url: string, text: string, root: string | undefined): MessageReference | undefined {
  const kind = linkKind(url, root);
  const label = text === url ? forgeLabel(url) ?? text : text;
  return kind && label ? { kind, href: url, label } : undefined;
}

export function codeReference(code: string, root: string | undefined): MessageReference | undefined {
  const address = localAddress(code);
  if (address) return { kind: "web", href: address, label: address };
  const path = inlineCodeFilePath(code);
  return path && fileTarget(path, root) ? { kind: "file", href: path, label: path } : undefined;
}

export function createLinkTagger() {
  let prefix: { source: string; root: string | undefined; text: string; fence: string | null } | undefined;
  return (markdown: string, root: string | undefined, streaming = false) => {
    if (!streaming) {
      prefix = undefined;
      return mayHaveLink(markdown) ? tagLines(markdown, root, null).text : markdown;
    }
    if (prefix && (prefix.root !== root || !markdown.startsWith(prefix.source))) prefix = undefined;
    const start = prefix?.source.length ?? 0;
    const end = markdown.lastIndexOf("\n") + 1;
    if (end > start) {
      const block = tagLines(markdown.slice(start, end), root, prefix?.fence ?? null);
      prefix = { source: markdown.slice(0, end), root, text: (prefix?.text ?? "") + block.text, fence: block.fence };
    }
    const tail = markdown.slice(end);
    const tagged = !prefix?.fence && mayHaveLink(tail) ? tagLines(tail, root, null).text : tail;
    return (prefix?.text ?? "") + tagged;
  };
}
