import type { GuideExcerptView } from "../../../store/types";
import type { DiffFile } from "../../../ui/PatchView";
import type { diffLines } from "../diffLines";

export type GuideJump = { path: string; range?: Pick<GuideExcerptView, "side" | "start" | "end"> };

export function locateGuide(files: Pick<DiffFile, "index" | "path">[], lines: ReturnType<typeof diffLines>, jump: GuideJump) {
  const file = files.find((item) => item.path === jump.path);
  if (!file) return;
  if (!jump.range) return { path: file.path };
  const range = lines.excerpt(file.index, jump.range);
  if (range) return { path: file.path, range };
}
