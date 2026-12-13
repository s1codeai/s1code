import type { GuideExcerptView } from "../../../store/types";
import type { DiffViewRef } from "../../../ui/PatchView";

type Range = Pick<GuideExcerptView, "side" | "start" | "end">;
export type GuideJump = { path: string; range?: Range };

export function locateExcerpt(patch: string, index: number, range: Range) {
  let file = -1;
  let source: number | undefined;
  let joined = 0;
  let local = 0;
  const added = range.side === "new";
  for (const row of patch.split("\n")) {
    if (row.startsWith("diff --git ")) {
      if (++file > index) break;
      source = undefined;
      local = 0;
      continue;
    }
    const hunk = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(row);
    if (hunk) {
      source = Number(hunk[added ? 2 : 1]);
      continue;
    }
    if (source === undefined || (!row.startsWith(" ") && !row.startsWith(added ? "+" : "-"))) continue;
    if (file === index && source === range.start && !row.startsWith(" ")) {
      return { local, start: joined, end: joined + range.end - range.start };
    }
    source++;
    local++;
    joined++;
  }
}

export async function jumpToGuide(view: DiffViewRef, patch: string, jump: GuideJump) {
  const file = (await view.files()).find((item) => item.path === jump.path);
  if (!file) return false;
  if (file.collapsed) view.expandFile(file.path);
  const range = jump.range;
  if (!range) {
    view.scrollToFile(file.path);
    return true;
  }
  const position = locateExcerpt(patch, file.index, range);
  if (!position) return false;
  const hunk = (await view.hunks()).find((item) => {
    const start = range.side === "new" ? item.newStart : item.oldStart;
    const length = range.side === "new" ? item.newLines : item.oldLines;
    return item.file === file.index && start <= position.local && position.local < start + length;
  });
  if (!hunk) return false;
  const offset = range.side === "new" ? position.local - hunk.newStart + hunk.oldLines : position.local - hunk.oldStart;
  const box = (await view.hunkBounds()).find((item) => item.index === hunk.index)?.bounds;
  if (box && offset > 1) {
    const rowHeight = box.size.height / (hunk.newLines + hunk.oldLines);
    view.setScrollOffset({ x: 0, y: box.origin.y + (offset - 1) * rowHeight });
  } else view.goToHunk(hunk.index);
  view.setSelectedLines({ side: range.side, start: position.start, end: position.end });
  return true;
}
