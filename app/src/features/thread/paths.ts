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
  const index = trimmed.lastIndexOf("/");
  return index >= 0 ? trimmed.slice(index + 1) : trimmed;
}

export type ImageSource = { url: string } | { path: string };

const DIRECT_IMAGE = /^(?:https?:|data:|blob:)/i;
const URI_SCHEME = /^[a-z][a-z0-9+.-]*:/i;
const DRIVE_PATH = /^[a-z]:[\\/]/i;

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
  const drive = DRIVE_PATH.test(path);
  if (URI_SCHEME.test(path) && !drive) return null;
  return { path: base && !drive && !path.startsWith("/") ? `${base}/${path}` : path };
}
