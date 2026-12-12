import { windowSize } from "nsh";
import { titleBar } from "nsh/desktop";

function widthClass(): "wide" | "compact" | "narrow" {
  const width = windowSize().width;
  if (width >= 900) return "wide";
  if (width >= 600) return "compact";
  return "narrow";
}

export const popupMargin = () => titleBar().height;
export const hoverMargin = () => Math.max(8, popupMargin());
const fitHover = (size: number, preferred: number) => Math.max(0, Math.min(preferred, size - 2 * (hoverMargin() + 1)));
export const hoverWidth = (preferred = 320) => fitHover(windowSize().width, preferred);
export const hoverHeight = () => fitHover(windowSize().height, 440);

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
