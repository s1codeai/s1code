import { platform } from "nsh";
import { firstBy } from "../../lib/collections";
import { settingsIn } from "../../store/session";
import type { ProjectView } from "../../store/types";

export function workspaceLookup(projects: ProjectView[]) {
  const paths = firstBy(projects, project => project.workspaceRoot);
  const repositories = new Map<string, ProjectView>();
  for (const project of projects) {
    const identity = project.repositoryIdentity;
    if (!identity) continue;
    for (const key of [identity.canonicalKey, identity.originKey]) {
      if (key && !repositories.has(key)) repositories.set(key, project);
    }
  }
  return {
    folder: (path: string) => paths.get(path),
    repository: (name: string | null) => name ? repositories.get(`github.com/${name}`.toLowerCase()) : undefined,
  };
}

export type ProjectQuery =
  | { kind: "browse"; path: string | null }
  | { kind: "repository"; repository: string; url: string }
  | { kind: "remote"; url: string; name: string }
  | { kind: "owner"; query: string; repository: string | null }
  | { kind: "name"; name: string };

const githubLinks = [
  /^(?:https?:\/\/)?(?:www\.)?github\.com\/([\w.-]+)\/([\w.-]+)(?:[/?#].*)?$/i,
  /^(?:ssh:\/\/)?git@github\.com[:/]([\w.-]+)\/([\w.-]+?)(?:\.git)?\/?$/i,
];

const githubOwner = /^(?:https?:\/\/)?(?:www\.)?github\.com\/([\w.-]+)\/?$/i;

const realPart = (part: string) => part !== "." && part !== "..";

export function isRepositoryShorthand(value: string): boolean {
  const match = /^([\w.-]+)\/([\w.-]+)$/.exec(value);
  return match !== null && match.slice(1).every(realPart);
}

export const checkoutKey = (identity: ProjectView["repositoryIdentity"]) => identity?.originKey ?? identity?.canonicalKey;

export function githubCheckout(key: string | undefined) {
  const slug = key?.startsWith("github.com/") ? key.slice("github.com/".length) : "";
  return isRepositoryShorthand(slug) ? slug : undefined;
}

export const githubCloneUrl = (repository: string) => `https://github.com/${repository}.git`;

export function isPathQuery(value: string): boolean {
  return /^(?:~(?:[/\\]|$)|\/|\.{1,2}(?:[/\\]|$)|[a-z]:[\\/]|\\\\)/i.test(value);
}

function githubRepository(value: string): { repository: string; url: string } | null {
  for (const pattern of githubLinks) {
    const match = pattern.exec(value);
    const owner = match?.[1];
    const name = match?.[2]?.replace(/\.git$/i, "");
    if (!owner || !name || !realPart(owner) || !realPart(name)) continue;
    const repository = `${owner}/${name}`;
    return { repository, url: value.startsWith("git@") || value.startsWith("ssh://") ? value : githubCloneUrl(repository) };
  }
  return null;
}

export function classifyProjectQuery(query: string): ProjectQuery {
  const text = query.trim();
  if (!text) return { kind: "browse", path: null };
  if (isPathQuery(text)) return { kind: "browse", path: text };
  const link = githubRepository(text);
  if (link && !isRepositoryShorthand(text)) return { kind: "repository", ...link };
  const owner = githubOwner.exec(text)?.[1];
  if (owner && realPart(owner)) return { kind: "owner", query: `${owner}/`, repository: null };
  if (/^[\w.-]+\/[\w.-]*$/.test(text)) return { kind: "owner", query: text, repository: isRepositoryShorthand(text) ? text : null };
  const remote = text.includes("://") || /^[^@\s/]+@[^:\s/]+:/.test(text) ? remotePath(text) : { segments: [] };
  const name = (remote.segments.at(-1) ?? "").replace(/\.git$/, "");
  if (name && realPart(name)) return { kind: "remote", url: text, name };
  return { kind: "name", name: text };
}

export function remotePath(value: string): { host?: string; segments: string[] } {
  const text = value.trim();
  if (platform.os === "windows" && /^(?:[a-z]:[\\/]|\\\\)/i.test(text)) {
    return { segments: text.split(/[\\/]/).filter(Boolean) };
  }
  if (isRepositoryShorthand(text)) return { host: "github.com", segments: text.split("/") };
  if (text.includes("://")) {
    try {
      const url = new URL(text);
      const path = decodeURIComponent(url.pathname);
      return { host: url.hostname || undefined, segments: path.split("/").filter(Boolean) };
    } catch {
      return { segments: [] };
    }
  }
  const scp = /^(?:[^@\s/]+@)?(\[[^\]]+\]|[^@/:\s]+):([^:].*)$/.exec(text);
  if (scp) return { host: scp[1], segments: (scp[2]?.split("?")[0] ?? "").split("/").filter(Boolean) };
  if (/^(?:\/|~\/|\.{1,2}\/)/.test(text)) return { segments: text.split("/").filter(Boolean) };
  return { segments: [] };
}

export function projectBase(envId: string): string {
  const base = settingsIn(envId).addProjectBaseDirectory.trim();
  const directory = (platform.os === "windows" ? base.replace(/\\/g, "/") : base).replace(/\/+$/, "");
  if (!directory) return "~";
  const absoluteDrivePath = platform.os === "windows" && /^[a-z]:\//i.test(directory);
  return absoluteDrivePath || /^(?:~(?:\/|$)|\/|\.{1,2}\/)/.test(directory) ? directory : "~/" + directory;
}

function safePathSegments(segments: string[]): boolean {
  return segments.every((part) => realPart(part) && /^[\w.:[\]-]+$/.test(part));
}

export function cloneLocation(url: string, envId: string) {
  const { host, segments } = remotePath(url);
  const name = (segments.at(-1) ?? "").replace(/\.git$/, "");
  if (!name || !realPart(name)) return { name: "", path: "" };
  const safeParts = safePathSegments(segments) && host && safePathSegments([host]);
  const folder = settingsIn(envId).ghqCloneLayout && safeParts ? [host, ...segments.slice(0, -1), name].join("/") : name;
  return { name, path: projectBase(envId) + "/" + folder };
}

export function folderOf(path: string): string {
  const index = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return index < 0 ? path : path.slice(0, index);
}

export function leafOf(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).at(-1) ?? "";
}
