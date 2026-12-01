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
export const composerInset = 8;

export function gutter(): number {
  switch (widthClass()) {
    case "wide":
      return 24;
    case "compact":
      return 16;
    default:
      return 12;
  }
}

export function columnStyle() {
  return { maxWidth: columnWidth, paddingHorizontal: gutter() };
}

export function composerStyle() {
  return { maxWidth: columnWidth - 2 * gutter() + 2 * composerInset };
}

export function composerGutter(): number {
  return gutter() - composerInset;
}
