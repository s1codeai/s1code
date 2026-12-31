import type { GitFileStatus, WorkspaceEntryView } from "../../store/types";

export type DirState = {
  entries: WorkspaceEntryView[] | null;
  loading: boolean;
  error: string | null;
  truncated: boolean;
};

export type TreeRow = { entry: WorkspaceEntryView; depth: number; open: boolean };

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "0 B";
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb < 10 ? kb.toFixed(1) : Math.round(kb)} KB`;
  const mb = kb / 1024;
  return `${mb < 10 ? mb.toFixed(1) : Math.round(mb)} MB`;
}

export function flattenTree(dirs: Map<string, DirState>, open: ReadonlySet<string>): TreeRow[] {
  const rows: TreeRow[] = [];
  const walk = (dir: string, depth: number) => {
    for (const entry of dirs.get(dir)?.entries ?? []) {
      const isOpen = entry.kind === "dir" && open.has(entry.path);
      rows.push({ entry, depth, open: isOpen });
      if (isOpen) walk(entry.path, depth + 1);
    }
  };
  walk("", 0);
  return rows;
}

const gitLetters: Record<GitFileStatus, string> = {
  added: "A",
  untracked: "U",
  deleted: "D",
  renamed: "R",
  modified: "M",
  conflicted: "C",
};

export function gitLetter(status: GitFileStatus | null): string | null {
  return status ? gitLetters[status] : null;
}


export type DiffTreeRow<T> = { kind: "directory"; path: string } | { kind: "file"; file: T; name: string };

export function groupDiffFiles<T extends { path: string }>(files: T[]): DiffTreeRow<T>[] {
  const folders = new Map<string, DiffTreeRow<T>[]>();
  for (const file of files) {
    const slash = file.path.lastIndexOf("/");
    const folder = file.path.slice(0, Math.max(slash, 0));
    const row: DiffTreeRow<T> = { kind: "file", file, name: file.path.slice(slash + 1) };
    const group = folders.get(folder);
    if (group) group.push(row);
    else folders.set(folder, [row]);
  }
  return [...folders].flatMap<DiffTreeRow<T>>(([path, rows]) => path ? [{ kind: "directory", path }, ...rows] : rows);
}
