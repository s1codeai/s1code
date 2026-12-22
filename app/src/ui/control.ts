import { context } from "nsh";
import { rowHitSlop, type HitSlop } from "./hitSlop";

export const corner = {
  cell: "rounded-(--radius-cell)",
  glyph: "rounded-(--radius-glyph) corner-squircle",
  compact: "rounded-(--radius-compact) corner-squircle",
  row: "rounded-(--radius-row) corner-squircle",
  box: "rounded-(--radius-box) corner-squircle",
  card: "rounded-(--radius-card) corner-squircle",
  dock: "rounded-(--radius-dock) corner-squircle",
  bubble: "rounded-(--radius-bubble) corner-squircle",
  composer: "rounded-(--radius-composer) corner-squircle",
  sheet: "rounded-t-(--radius-dock) corner-squircle",
  compactStart: "rounded-l-(--radius-compact) corner-squircle",
  compactEnd: "rounded-r-(--radius-compact) corner-squircle",
  rowStart: "rounded-l-(--radius-row) corner-squircle",
  rowEnd: "rounded-r-(--radius-row) corner-squircle",
  round: "rounded-full",
  roundStart: "rounded-l-full",
  roundEnd: "rounded-r-full",
} as const;

export type ControlHeight = 20 | 24 | 28 | 32 | 36;
type ControlSpec = { height: string; min: string; square: string; corner: string; pad: string; iconPad: string; trailPad: string };

export const control: Record<ControlHeight, ControlSpec> = {
  20: { height: "h-5", min: "min-h-5", square: "size-5", corner: corner.glyph, pad: "px-1.5", iconPad: "px-1.5", trailPad: "px-1.5" },
  24: { height: "h-6", min: "min-h-6", square: "size-6", corner: corner.compact, pad: "px-2", iconPad: "pl-1.5 pr-2", trailPad: "pl-2 pr-1.5" },
  28: { height: "h-7", min: "min-h-7", square: "size-7", corner: corner.row, pad: "px-3", iconPad: "pl-2.5 pr-3", trailPad: "pl-3 pr-2.5" },
  32: { height: "h-8", min: "min-h-8", square: "size-8", corner: corner.box, pad: "px-2.5", iconPad: "px-2.5", trailPad: "px-2.5" },
  36: { height: "h-9", min: "min-h-9", square: "size-9", corner: corner.round, pad: "px-4", iconPad: "pl-3.5 pr-4", trailPad: "pl-4 pr-3.5" },
};

export type RowHeight = 24 | 28;
export type ControlSize = "regular" | "small";
const sizeHeights: Record<ControlSize, RowHeight> = { regular: 28, small: 24 };
export const besideIcon: Record<RowHeight, 14 | 16> = { 24: 14, 28: 16 };

export const capsule = `h-7 min-w-0 flex-row items-center pl-2 pr-[3px] ${corner.round}`;

export const PITCH = 28;
type Row = { height: RowHeight; gap: number };
export const RowControls = context<Row | undefined>(undefined);

export function rowSlot(): { height: (size?: ControlSize) => RowHeight; hitSlop: (inset: number) => number | HitSlop } {
  const row = RowControls();
  return {
    height: (size) => size ? sizeHeights[size] : row?.height ?? 28,
    hitSlop: (inset) => (row ? rowHitSlop(inset, row.gap, row.gap) : inset),
  };
}
