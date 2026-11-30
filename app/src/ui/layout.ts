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
