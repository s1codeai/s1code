import type { GitFileStatus, WorkspaceEntryView } from "../../store/workbench";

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

export function flattenTree(dirs: Map<string, DirState>, open: Set<string>): TreeRow[] {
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

export function gitLetter(status: GitFileStatus | null): string | null {
  switch (status) {
    case "added":
      return "A";
    case "untracked":
      return "U";
    case "deleted":
      return "D";
    case "renamed":
      return "R";
    case "modified":
      return "M";
    case "conflicted":
      return "C";
    default:
      return null;
  }
}
