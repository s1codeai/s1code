import { isDrivePath } from "../../store/session";

export function relativePath(path: string, root: string | undefined): string {
  if (!root) return path;
  const base = root.endsWith("/") ? root : `${root}/`;
  return path.startsWith(base) ? path.slice(base.length) : path;
}

export function safeDecode(text: string): string {
  try {
    return decodeURIComponent(text);
  } catch {
    return text;
  }
}

export function baseName(path: string): string {
  const trimmed = path.endsWith("/") ? path.slice(0, -1) : path;
  const index = Math.max(trimmed.lastIndexOf("/"), trimmed.lastIndexOf("\\"));
  return index >= 0 ? trimmed.slice(index + 1) : trimmed;
}

export function compactPaths(paths: string[]): Map<string, string> {
  const names = new Map(paths.map(path => [path, baseName(path)]));
  let pending = [...names.keys()];
  while (pending.length > 1) {
    const counts = new Map<string, number>();
    for (const path of pending) {
      const name = names.get(path) ?? path;
      counts.set(name, (counts.get(name) ?? 0) + 1);
    }
    pending = pending.filter(path => {
      const name = names.get(path) ?? path;
      if (counts.get(name) === 1 || name.length >= path.length) return false;
      const directory = path.slice(0, -name.length - 1);
      names.set(path, `${baseName(directory)}/${name}`);
      return true;
    });
  }
  return names;
}

export function besideFile(url: string, folder: string): string {
  const address = safeDecode(url.trim());
  if (!address || /^(?:[a-z][a-z0-9+.-]*:|[/\\#~])/i.test(address)) return address;
  const parts: string[] = [];
  for (const part of `${folder}/${address}`.split("/")) {
    if (part === "..") {
      if (!parts.length) return address;
      parts.pop();
    } else if (part && part !== ".") parts.push(part);
  }
  return `${folder.startsWith("/") ? "/" : ""}${parts.join("/")}`;
}

export type ImageSource = { url: string } | { path: string };

const DIRECT_IMAGE = /^(?:https?:|data:|blob:)/i;
const URI_SCHEME = /^[a-z][a-z0-9+.-]*:/i;

export function imageSource(src: string, base?: string): ImageSource | null {
  const value = src.trim();
  if (!value || value.startsWith("#") || value.startsWith("?")) return null;
  if (DIRECT_IMAGE.test(value)) return { url: value };
  if (value.startsWith("//")) return { url: `https:${value}` };
  const fileUrl = /^file:/i.test(value);
  if (fileUrl && !/^file:\/\/(?:localhost)?\//i.test(value)) return null;
  const raw = fileUrl ? value.replace(/^file:\/\/(?:localhost)?/i, "") : value;
  const decoded = safeDecode(raw.split(/[?#]/, 1)[0] ?? "");
  const path = /^\/[a-z]:[\\/]/i.test(decoded) ? decoded.slice(1) : decoded;
  if (!path || /^[\\/]{2}/.test(path) || path.startsWith("~")) return null;
  const drive = isDrivePath(path);
  if (URI_SCHEME.test(path) && !drive) return null;
  return { path: base && !drive ? besideFile(path, base) : path };
}
