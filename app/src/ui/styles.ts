import { context } from "nsh";
import { control, corner } from "./control";
import { isCompact } from "./layout";

export const CapsuleControls = context(false);
export const InPopover = context(false);
export const DialogSubmit = context<(() => void) | undefined>(undefined);

export type Tone = "1" | "2" | "3" | "4" | "on-ink" | "on-material" | "warning" | "success" | "destructive" | "focus" | "link" | "reference" | "merged" | "diff-blue" | "diff-orange";

export const focusRing = "focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-focus";
export const targetFocus = "focus:bg-surface-2";
export const fieldFocus = "focus-within:border-fg-4";
export const handleFocus = "group-focus-visible:w-1 group-focus-visible:bg-focus";
export const referenceHover = "hover:bg-reference-hover focus-visible:bg-reference-hover";
export const rowHover = "hover:bg-surface-2";
export const rowHeld = "bg-surface-2";
export const rowSelected = "bg-surface-3";
export const rowGroup = `group ${corner.row}`;
export const flatRow = "flex-row items-center gap-2 px-3";
export const flatNote = "pl-[34px] pr-3 pt-1.5";
export const rowShell = `min-w-0 flex-row items-center ${corner.row} ${rowHover}`;
export const headingFill = `-ml-2 h-7 min-w-0 shrink flex-row items-center gap-1 px-2 group-hover:bg-surface-2 ${corner.row}`;
export const cardFrame = `border border-line-1 bg-surface-1 ${corner.card}`;
export const insetCard = `border border-line-1 bg-raised ${corner.box}`;
export const cardRow = "h-9.5 min-w-0 flex-row items-center gap-1 px-[3px]";
export const cardRowFlush = "-mx-[11px]";
export const pressScale = "transition-transform duration-150 ease-out active:scale-[0.97] motion-reduce:scale-100";
export const linkCursor = "cursor-pointer";
export const sheetPress = "active:bg-surface-2";
export const thumbPress = "active:scale-x-110 active:delay-100 motion-reduce:scale-100";
export const raised = "border border-line-1 bg-raised";
export const floating = "border border-line-2 bg-raised";
export const hintSurface = `${floating} text-pretty shadow-md`;
export const roundTrigger = `size-7 items-center justify-center ${corner.round} hover:opacity-90 ${pressScale}`;
export const stopDot = "size-[3px] rounded-full bg-fg-4";
export const dockFrame = `w-full ${corner.dock} ${floating} shadow-sm`;
export const askRoom = "w-full max-w-[560px] p-px";
export const projectFrame = `${corner.bubble} border border-line-2 bg-raised`;
export const itemFrame = `${projectFrame} hover:border-fg-4`;
export const messageRoom = "min-w-0 max-w-[560px] shrink";
export const projectBubble = {
  agent: `relative max-w-full px-[13px] py-[7px] ${projectFrame}`,
  user: `relative max-w-full ${corner.bubble} bg-surface-3 px-3.5 py-2`,
};
export const besideBox = { start: "justify-end pr-1.5", end: "pl-[7px]" };
export const askInset = { head: "px-[13px] pt-[11px]", list: "px-[7px] pb-[7px] pt-1", body: "px-[13px] py-1", foot: "flex-row items-center gap-1.5 p-[7px]", note: "px-[13px] pb-[11px]" };
export const replyInset = { line: "pl-[7px] pr-1", stacked: "pl-3.5 pr-[11px]" };
export const dockInset = { head: "w-full flex-row items-center px-[5px] pt-[5px]", list: "px-[5px] pb-2.5", text: "pl-[30px] pr-1.5" };
export const composerFrame = {
  line: `w-full relative flex-row items-center overflow-hidden ${corner.composer} ${raised} p-[7px]`,
  replying: `w-full relative flex-row flex-wrap items-center overflow-hidden ${corner.composer} ${raised} p-[7px]`,
  stacked: `w-full relative flex-col overflow-hidden ${corner.composer} ${raised} py-[7px]`,
};
export const contextFill = "hover:bg-surface-2 aria-expanded:bg-surface-2";
export const contextGroupFill = "group-hover:bg-surface-2 aria-expanded:bg-surface-2";
export const capsuleHead = `h-7 flex-row items-center gap-1 pl-1.5 pr-2.5 hover:bg-on-material/10 ${corner.roundStart}`;
export const contextClear = "absolute inset-y-0 left-0.5 justify-center opacity-0 group-hover:opacity-100 group-focus-within:opacity-100";
export const pickerHead = "h-10 min-w-0 flex-row items-center gap-0.5 border-b border-line-1 pl-[11px] pr-2.5";
export const menuInset = "p-[3px]";
export const cardInset = {
  top: "h-[3px] shrink-0",
  head: "mx-[3px] mb-1 mt-[3px] h-7 shrink-0 flex-row items-center gap-2 px-2",
  body: "px-[3px] pb-[3px]",
};
export const fieldJoin = { lead: "pl-[9px]", rest: "-ml-[7px]" };
export const pickerList = "gap-0.5 p-[5px]";
export const suggestList = "px-1 py-[3px]";
export const commentFrame = `gap-1.5 border border-line-2 bg-raised p-[5px] ${corner.bubble}`;
export const plusPlace = "absolute bottom-[7px] left-[7px] shrink-0";
export const composerEnd = "pr-[7px]";
export const fieldFrame = `border bg-raised ${corner.row}`;
export const noteField = `px-[7px] py-[3px] border-line-2 ${fieldFrame}`;
export const searchFrame = `gap-2 border-line-2 pl-[7px] pr-[3px] ${fieldFrame} ${control[28].height}`;
export const floatingNote = `border border-line-2 py-[7px] pl-3 pr-[7px] ${corner.composer}`;
export const sayFrame = `min-h-9 flex-row items-end gap-1 border border-line-2 bg-raised py-[3px] pl-3 pr-[3px] ${corner.composer}`;
export const feedText = "min-w-0 flex-1 pt-[3px]";
export const titlePill = `h-9.5 max-w-full min-w-0 flex-row items-center gap-2 pl-[7px] pr-4 shadow-md ${floating} ${corner.round}`;
const pillMove = "duration-180 ease-out motion-reduce:transition-none";
export const projectPill = {
  row: `h-9.5 max-w-full min-w-0 flex-row items-center gap-2 pl-[7px] pr-4 ${corner.round}`,
  ground: `pointer-events-none absolute inset-y-0 left-0 right-0 shadow-md transition-all ${pillMove} ${floating} ${corner.round} group-hover:-right-3.5`,
  arrow: `pointer-events-none absolute inset-y-0 -right-0.5 justify-center opacity-0 transition-opacity ${pillMove} group-hover:opacity-100`,
};
export const reelFrame = `h-8.5 ${corner.box}`;
export const textFrame = `border bg-raised ${corner.card}`;
export const well = `${corner.box} bg-surface-1`;
export const settingCell = "border-t border-line-1 px-3";
export const softCard = `${corner.card} bg-surface-1`;
export const callout = `${corner.box} bg-surface-2 px-2.5 py-2`;
export const tag = `h-5 flex-row items-center bg-surface-2 ${corner.glyph}`;
export const valueFrame = `flex-row items-center gap-2 bg-surface-2 py-1 pl-3 pr-1 ${corner.card}`;
export const bubbleFrame = `max-w-full ${corner.bubble} bg-bubble px-3 py-2`;
export const toolbarFrame = `p-[3px] ${corner.box} ${floating}`;
export const traceRow = `-mx-2 px-2 py-[3px] ${corner.row}`;
export const traceLine = `-mx-1 max-w-full self-start px-1 ${corner.compact}`;
export const panel = `${corner.card} border border-line-1 bg-raised`;

export function controlCorner(height: 24 | 28, capsule: boolean): string {
  return capsule ? corner.round : control[height].corner;
}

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

export const markHover = `-m-0.5 ${corner.glyph} hover:bg-surface-2 aria-expanded:bg-surface-2`;

export const bodyText = () => (isCompact() ? "text-[14px] leading-[22px]" : "text-[15px] leading-6");

export function classes(...parts: (string | false | undefined)[]): string {
  return parts.filter(Boolean).join(" ");
}
