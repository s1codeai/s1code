export type ChangedFile = { path: string; additions: number; deletions: number };
export type ChangedFolder = { path: string; files: number; additions: number; deletions: number; first: string };

const weight = (file: ChangedFile) => file.additions + file.deletions;

export function byWeight<T extends ChangedFile & { status?: string }>(files: T[]): T[] {
  const conflicted = (file: T) => file.status === "conflicted" ? 1 : 0;
  return files.toSorted((a, b) => conflicted(b) - conflicted(a) || weight(b) - weight(a) || a.path.localeCompare(b.path));
}

const folderAt = (path: string, depth: number) => path.split("/").slice(0, -1).slice(0, depth).join("/");

function split(files: ChangedFile[], folder: string): Map<string, ChangedFile[]> {
  const depth = folder ? folder.split("/").length + 1 : 1;
  const parts = new Map<string, ChangedFile[]>();
  for (const file of files) {
    const key = folderAt(file.path, depth);
    parts.set(key, [...parts.get(key) ?? [], file]);
  }
  return parts;
}

export function changedFolders(files: ChangedFile[], limit: number): ChangedFolder[] {
  let groups = split(files, "");
  const settled = new Set<string>();
  while (groups.size < limit * 2) {
    const [largest] = [...groups].filter(([path]) => !settled.has(path)).toSorted((a, b) => b[1].length - a[1].length);
    if (!largest) break;
    const [path, members] = largest;
    const parts = split(members, path);
    if (parts.size === 1 && parts.has(path)) {
      settled.add(path);
      continue;
    }
    if (parts.size > 1 && members.length <= Math.max(2, files.length / (limit * 2))) {
      settled.add(path);
      continue;
    }
    groups = new Map([...groups].filter(([key]) => key !== path));
    for (const [key, value] of parts) {
      groups.set(key, value);
      if (key === path) settled.add(key);
    }
  }
  return [...groups].map(([path, members]) => ({
    path, files: members.length, first: byWeight(members)[0]?.path ?? "",
    additions: members.reduce((sum, file) => sum + file.additions, 0), deletions: members.reduce((sum, file) => sum + file.deletions, 0),
  })).toSorted((a, b) => weight({ ...b }) - weight({ ...a }) || a.path.localeCompare(b.path)).slice(0, limit);
}
