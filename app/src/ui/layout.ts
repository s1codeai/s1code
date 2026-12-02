import { windowSize } from "nsh";

export type WidthClass = "wide" | "compact" | "narrow";

export function widthClass(): WidthClass {
  const width = windowSize().width;
  if (width >= 900) return "wide";
  if (width >= 600) return "compact";
  return "narrow";
}

export const isNarrow = () => widthClass() === "narrow";
export const isCompact = () => widthClass() === "compact";
export const isWide = () => widthClass() === "wide";

export const columnWidth = 760;
export const composerInset = 8 + 1;

export function readingGutter(paneWidth: number): number {
  if (paneWidth < 480) return 16;
  if (paneWidth < 640) return 24;
  return 32;
}

export function composerTextMaxHeight(): number {
  const lineHeight = 24;
  const lines = Math.floor(windowSize().height / 3 / lineHeight);
  return Math.max(2, Math.min(16, lines)) * lineHeight;
}
