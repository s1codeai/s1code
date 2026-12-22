import type { GuideExcerptView } from "../../../store/types";
import type { PaneFile } from "../../workbench/DiffFiles";
import { diffLines } from "../diffLines";

export type GuideJump = { path: string; range?: Pick<GuideExcerptView, "side" | "start" | "end"> };

export function locateGuide(files: Pick<PaneFile, "path" | "patch">[], jump: GuideJump): GuideJump | undefined {
  const file = files.find((item) => item.path === jump.path);
  if (!file) return;
  if (!jump.range) return { path: file.path };
  return diffLines([file.patch]).excerpt(0, jump.range) ? { path: file.path, range: jump.range } : undefined;
}
