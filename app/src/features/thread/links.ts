import { relativePath } from "./paths";

export type ThreadTarget = { envId: string; threadId: string };
export type FileLinkTarget = { path: string; line?: number };

const LOCAL = "local";

export function threadTarget(url: string): ThreadTarget | null {
  const [scheme, rest] = url.split("://", 2);
  if (rest === undefined) return null;
  const parts = rest.split("/").map((part) => {
    try {
      return decodeURIComponent(part);
    } catch {
      return part;
    }
  });
  if (scheme === "s1-thread") {
    if (parts[0] === "v1" && parts.length === 2 && parts[1]) return { envId: LOCAL, threadId: parts[1] };
    if (parts[0] === "v2" && parts.length === 3 && parts[1] && parts[2]) return { envId: parts[1], threadId: parts[2] };
    return null;
  }
  if (scheme === "s1-context" && parts[0] === "v1" && parts[1] === "thread" && parts.length === 3 && parts[2]) {
    return { envId: LOCAL, threadId: parts[2] };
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
