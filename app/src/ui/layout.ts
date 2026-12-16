import { horizontalSizeClass, windowSize } from "nsh";
import { titleBar } from "nsh/desktop";

export const popupMargin = () => titleBar().height;
export const hoverMargin = () => Math.max(8, popupMargin());
const fitHover = (size: number, preferred: number) => Math.max(0, Math.min(preferred, size - 2 * (hoverMargin() + 1)));
export const hoverWidth = (preferred = 320) => fitHover(windowSize().width, preferred);
export const hoverHeight = () => fitHover(windowSize().height, 440);

export const isNarrow = () => horizontalSizeClass() === "compact";
export const isWide = () => windowSize().width >= 900;
export const isCompact = () => !isNarrow() && !isWide();

export const columnWidth = 760;
export const settingsColumnWidth = 760;
export const composerInset = 8;
export const composerOverhang = 13;
export const composerLineHeight = 24;

export const readingPane = "@container";
export const readingGutter = "px-[21px] @[359px]:px-[25px] @[639px]:px-8";
export const composerGutter = "px-2 @[359px]:px-3 @[639px]:px-[19px]";
export const readingRail = "hidden flex-col @[360px]:flex";

export function composerTextMaxHeight(): number {
  const lines = Math.floor(windowSize().height / 3 / composerLineHeight);
  return Math.max(2, Math.min(16, lines)) * composerLineHeight;
}
