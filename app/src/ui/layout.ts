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

export const composerControlCenter = composerInset + 24 / 2;

export function composerGutter(paneWidth: number): number {
  if (paneWidth < 360) return 8;
  if (paneWidth < 640) return 12;
  return 16;
}

export function composerTextMaxHeight(): number {
  const lineHeight = 24;
  const lines = Math.floor(windowSize().height / 3 / lineHeight);
  return Math.max(2, Math.min(16, lines)) * lineHeight;
}
