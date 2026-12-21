import { context } from "nsh";
import { isCompact } from "./layout";

export const CapsuleControls = context(false);
export const InPopover = context(false);

export type Tone = "1" | "2" | "3" | "4" | "on-ink" | "on-material" | "warning" | "success" | "destructive" | "focus" | "link" | "reference" | "merged" | "diff-blue" | "diff-orange";

export const focusRing = "focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-focus";
export const targetFocus = "focus:ring-2 focus:ring-inset focus:ring-focus";
export const fieldFocus = "focus-within:border-focus focus-within:ring-[3px] focus-within:ring-inset focus-within:ring-focus/24";
export const handleFocus = "group-focus-visible:w-1 group-focus-visible:bg-focus";
export const referenceHover = "hover:bg-reference-hover focus-visible:bg-reference-hover";
export const rowHover = "hover:bg-surface-2";
export const pressScale = "transition-transform duration-150 ease-out active:scale-[0.97] motion-reduce:scale-100";
export const linkCursor = "cursor-pointer";
export const sheetPress = "active:bg-surface-2";
export const thumbPress = "active:scale-x-110 active:delay-100 motion-reduce:scale-100";
export const raised = "border border-line-1 bg-raised";
export const floating = "border border-line-2 bg-raised";
export const hintSurface = `${floating} text-pretty shadow-md`;
export const well = "rounded-(--radius-box) bg-surface-1";
export const panel = "rounded-(--radius-card) border border-line-1 bg-raised";

export const textTone: Record<Tone, string> = {
  "1": "text-fg-1",
  "2": "text-fg-2",
  "3": "text-fg-3",
  "4": "text-fg-4",
  "on-ink": "text-on-ink",
  "on-material": "text-on-material",
  warning: "text-warning",
  success: "text-success",
  merged: "text-merged",
  destructive: "text-destructive",
  focus: "text-focus",
  link: "text-link",
  reference: "text-reference",
  "diff-blue": "text-diff-blue",
  "diff-orange": "text-diff-orange",
};

export const tintTone: Record<Tone, string> = {
  "1": "tint-fg-1",
  "2": "tint-fg-2",
  "3": "tint-fg-3",
  "4": "tint-fg-4",
  "on-ink": "tint-on-ink",
  "on-material": "tint-on-material",
  warning: "tint-warning",
  success: "tint-success",
  merged: "tint-merged",
  destructive: "tint-destructive",
  focus: "tint-focus",
  link: "tint-link",
  reference: "tint-reference",
  "diff-blue": "tint-diff-blue",
  "diff-orange": "tint-diff-orange",
};

export const iconSize: Record<12 | 14 | 16 | 18 | 32, string> = {
  12: "size-3",
  14: "size-3.5",
  16: "size-4",
  18: "size-[18px]",
  32: "size-8",
};

export type IconFit =
  | { size?: 28; iconSize?: 16 }
  | { size: 24 | 26; iconSize?: 14 | 16 }
  | { size: 20; iconSize: 14 };

export const boxRadius: Record<20 | 24 | 26 | 28, string> = {
  20: "rounded-(--radius-compact)",
  24: "rounded-(--radius-compact)",
  26: "rounded-(--radius-compact)",
  28: "rounded-(--radius-row)",
};

export function controlRadius(height: 24 | 28, capsule: boolean): string {
  return capsule ? "rounded-full" : boxRadius[height];
}

export const boxSize: Record<20 | 24 | 26 | 28, string> = {
  20: "size-5",
  24: "size-6",
  26: "size-[26px]",
  28: "size-7",
};

export const markHover = "-m-0.5 rounded-(--radius-glyph) hover:bg-surface-2 aria-expanded:bg-surface-2";

export const bodyText = () => (isCompact() ? "text-[14px] leading-[22px]" : "text-[15px] leading-6");

export function classes(...parts: (string | false | undefined)[]): string {
  return parts.filter(Boolean).join(" ");
}
