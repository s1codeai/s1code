import type { FileEntryView } from "../../store/client";

export type TreeRow =
  | { kind: "dir"; path: string; name: string; depth: number; open: boolean }
  | { kind: "file"; path: string; name: string; depth: number; entry: FileEntryView };

type DirBucket = {
  path: string;
  name: string;
  dirs: Map<string, DirBucket>;
  files: { name: string; entry: FileEntryView }[];
};

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "0 B";
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb < 10 ? kb.toFixed(1) : Math.round(kb)} KB`;
  const mb = kb / 1024;
  return `${mb < 10 ? mb.toFixed(1) : Math.round(mb)} MB`;
}

export function buildTreeRows(files: FileEntryView[], query: string, collapsed: Set<string>): TreeRow[] {
  const needle = query.trim().toLowerCase();
  const filtered = needle
    ? files.filter((entry) => entry.path.toLowerCase().includes(needle))
    : files;
  const root: DirBucket = { path: "", name: "", dirs: new Map(), files: [] };
  for (const entry of filtered) {
    const parts = entry.path.split("/").filter(Boolean);
    if (parts.length === 0) continue;
    let bucket = root;
    let prefix = "";
    for (let i = 0; i < parts.length - 1; i++) {
      const part = parts[i]!;
      prefix = prefix ? `${prefix}/${part}` : part;
      let next = bucket.dirs.get(part);
      if (!next) {
        next = { path: prefix, name: part, dirs: new Map(), files: [] };
        bucket.dirs.set(part, next);
      }
      bucket = next;
    }
    bucket.files.push({ name: parts[parts.length - 1]!, entry });
  }
  const rows: TreeRow[] = [];
  const walk = (bucket: DirBucket, depth: number) => {
    const dirs = Array.from(bucket.dirs.values()).sort((a, b) => a.name.localeCompare(b.name));
    for (const dir of dirs) {
      const open = needle.length > 0 || !collapsed.has(dir.path);
      rows.push({ kind: "dir", path: dir.path, name: dir.name, depth, open });
      if (open) walk(dir, depth + 1);
    }
    const sorted = [...bucket.files].sort((a, b) => a.name.localeCompare(b.name));
    for (const file of sorted) {
      rows.push({ kind: "file", path: file.entry.path, name: file.name, depth, entry: file.entry });
    }
  };
  walk(root, 0);
  return rows;
}
