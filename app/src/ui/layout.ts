import { computed, horizontalSizeClass, signal, windowSize, type Bounds, type Signal } from "nsh";
import { titleBar } from "nsh/desktop";
import { chatColumn } from "./appearance";

export const popupMargin = () => titleBar().height;
export const hoverMargin = () => Math.max(8, popupMargin());
const fitHover = (size: number, preferred: number) => Math.max(0, Math.min(preferred, size - 2 * (hoverMargin() + 1)));
export const hoverWidth = (preferred = 320) => fitHover(windowSize().width, preferred);
export const hoverHeight = () => fitHover(windowSize().height, 440);

export type PanelSize = "small" | "medium" | "large" | "wide";
export const panelWidths: Record<PanelSize, number> = { small: 240, medium: 280, large: 320, wide: 336 };
export const panelWidth = (size: PanelSize) => hoverWidth(panelWidths[size]);
export const menuWidths = { min: 160, max: panelWidths.large };

export const isNarrow = () => horizontalSizeClass() === "compact";
export const isWide = computed(() => windowSize().width >= 900);
export const isCompact = () => !isNarrow() && !isWide();

export const settingsColumnWidth = 760;
export const composerInset = 8;
export const composerOverhang = 13;
export const composerLineHeight = 24;

export const readingPane = "@container";
export const inlineAddressWidth = "max-w-44 @[400px]:max-w-60 @[480px]:max-w-76 @[639px]:max-w-104";
export const readingGutter = "px-[21px] @[359px]:px-[25px] @[639px]:px-8";
export function readingMargin(width: number): number {
  const gutter = width >= 359 ? 25 : 21;
  return Math.max(0, (width - chatColumn()) / 2) + (width >= 639 ? 32 : gutter);
}
export const composerGutter = "px-2 @[359px]:px-3 @[639px]:px-[19px]";

export function composerTextMaxHeight(): number {
  const lines = Math.floor(windowSize().height / 3 / composerLineHeight);
  return Math.max(2, Math.min(16, lines)) * composerLineHeight;
}

type HorizontalBounds = { x: number; width: number };

export function horizontalMeasurements() {
  const values = new Map<string, Signal<HorizontalBounds | undefined>>();
  const slot = (key: string) => {
    let entry = values.get(key);
    if (!entry) {
      entry = signal<HorizontalBounds | undefined>(undefined, {
        equals: (before, next) => before?.x === next?.x && before?.width === next?.width,
      });
      values.set(key, entry);
    }
    return entry;
  };
  return {
    get: (key?: string) => key === undefined ? undefined : slot(key)(),
    measure: (key: string, bounds: Bounds) => slot(key).set({ x: bounds.origin.x, width: bounds.size.width }),
  };
}
