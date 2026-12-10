import { windowSize } from "nsh";
import { titleBar } from "nsh/desktop";

function widthClass(): "wide" | "compact" | "narrow" {
  const width = windowSize().width;
  if (width >= 900) return "wide";
  if (width >= 600) return "compact";
  return "narrow";
}

export const popupMargin = () => titleBar().height;

export const isNarrow = () => widthClass() === "narrow";
export const isCompact = () => widthClass() === "compact";
export const isWide = () => widthClass() === "wide";

export const columnWidth = 760;
export const settingsColumnWidth = 760;
export const composerInset = 8 + 1;
export const composerOverhang = 13;

export function readingGutter(paneWidth: number): number {
  if (paneWidth < 360) return 21;
  if (paneWidth < 640) return 25;
  return 32;
}

export function composerTextMaxHeight(): number {
  const lineHeight = 24;
  const lines = Math.floor(windowSize().height / 3 / lineHeight);
  return Math.max(2, Math.min(16, lines)) * lineHeight;
}
