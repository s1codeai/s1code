import { type JSX, type ViewRef } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { classes, focusRing, linkCursor, pressScale, referenceHover } from "./styles";

type PressableShape = "filter" | "media" | "line" | "link" | "branch" | "row" | "band" | "inline" | "reference" | "fill" | "option" | "card" | "tile" | "dock" | "reel" | "round" | "float" | "knob" | "emote" | "chip" | "context" | "mark" | "rowMark" | "header" | "buttonPrimary" | "buttonArrow" | "rowPrimary" | "rowArrow" | "nextPrimary" | "nextArrow" | "softPrimary" | "softArrow" | "solidPrimary" | "solidArrow";

export type PressableProps = {
  label: string;
  description?: string;
  children: JSX.Element;
  expanded?: boolean;
  selected?: boolean;
  disabled?: boolean;
  focusable?: boolean;
  keepDisabledOpacity?: boolean;
  shape?: PressableShape;
  highlightSelected?: boolean;
  opensUrl?: boolean;
  tooltip?: JSX.Element;
  testID?: string;
  buttonRef?: (button: ViewRef) => void;
  onPress: () => void;
  onPressDown?: () => void;
  onHoverChange?: (hovered: boolean) => void;
};

const shapes: Record<PressableShape, string> = {
  media: "h-full w-full rounded-(--radius-glyph)",
  line: "self-start max-w-full rounded-(--radius-glyph)",
  link: "min-w-0 max-w-full shrink flex-row items-center rounded-(--radius-glyph)",
  branch: "min-w-0 max-w-full shrink flex-row items-center rounded-(--radius-compact) px-1 hover:bg-surface-2",
  inline: "rounded-(--radius-glyph)",
  reference: `rounded-(--radius-glyph) ${linkCursor} ${referenceHover}`,
  fill: "h-full min-w-0 flex-1 flex-row items-center gap-1 rounded-(--radius-glyph)",
  row: "w-full rounded-(--radius-row) hover:bg-surface-2",
  band: "w-full hover:bg-surface-2",
  option: "h-8 w-full shrink-0 flex-row items-center gap-2 rounded-(--radius-row) px-2.5 hover:bg-surface-2",
  card: "rounded-(--radius-row)",
  tile: `size-8 items-center justify-center rounded-(--radius-row) hover:bg-surface-2 selected:bg-surface-3 ${pressScale}`,
  dock: "relative h-full min-w-0 flex-1 flex-row items-center justify-center gap-1.5 rounded-(--radius-card)",
  round: `size-6 shrink-0 items-center justify-center rounded-full ${pressScale}`,
  float: `size-9 shrink-0 items-center justify-center rounded-full hover:bg-surface-2 ${pressScale}`,
  knob: `size-7 shrink-0 items-center justify-center rounded-full bg-surface-3 hover:bg-surface-4 selected:bg-knob ${pressScale}`,
  reel: "h-full shrink-0 flex-row items-center gap-[7px] px-[13px]",
  emote: `size-7 items-center justify-center rounded-(--radius-row) hover:bg-surface-2 selected:bg-surface-3 ${pressScale}`,
  chip: `h-7 flex-row items-center rounded-(--radius-row) px-2 hover:bg-surface-2 selected:bg-surface-3 ${pressScale}`,
  filter: `h-[22px] min-w-0 max-w-full flex-row items-center gap-1 rounded-full bg-surface-2 pl-2 pr-1.5 hover:bg-surface-3 ${pressScale}`,
  context: `min-w-0 shrink rounded-full hover:bg-surface-2 ${pressScale}`,
  mark: "h-3 w-6 justify-center pl-1",
  rowMark: `-mx-[5px] size-6 shrink-0 items-center justify-center rounded-(--radius-compact) hover:bg-surface-2 ${pressScale}`,
  header: "h-full min-w-0 flex-1 flex-row items-center rounded-(--radius-glyph) px-1",
  buttonPrimary: `min-w-0 shrink rounded-l-(--radius-row) hover:bg-surface-2 ${pressScale}`,
  buttonArrow: "shrink-0 rounded-r-(--radius-row)",
  rowPrimary: `min-w-0 flex-1 rounded-l-(--radius-row) hover:bg-surface-2 ${pressScale}`,
  rowArrow: "shrink-0 rounded-r-(--radius-row)",
  nextPrimary: `min-w-0 flex-1 hover:bg-surface-3 ${pressScale}`,
  nextArrow: "shrink-0",
  softPrimary: `min-w-0 flex-1 hover:bg-surface-4 ${pressScale}`,
  softArrow: "shrink-0",
  solidPrimary: `min-w-0 flex-1 hover:opacity-90 ${pressScale}`,
  solidArrow: "shrink-0",
};

const split = new Set<PressableShape>(["buttonPrimary", "buttonArrow", "rowPrimary", "rowArrow", "nextPrimary", "nextArrow", "softPrimary", "softArrow", "solidPrimary", "solidArrow"]);

export function Pressable(props: PressableProps) {
  const detail = () => props.shape !== undefined && split.has(props.shape);
  const disabledOpacity = () => detail() || props.keepDisabledOpacity ? "" : "disabled:opacity-40";
  const highlight = () => props.highlightSelected !== false && (props.shape === "row" || props.shape === "band" || props.shape === "option");
  return (
    <BaseButton
      testID={props.testID}
      ref={(button) => props.buttonRef?.(button)}
      accessibilityLabel={props.label}
      accessibilityDescription={props.description}
      selected={props.selected}
      expanded={props.expanded}
      disabled={props.disabled}
      focusable={props.focusable}
      tooltip={props.tooltip}
      onPress={props.onPress}
      onPressDown={props.onPressDown}
      onMouseEnter={props.onHoverChange && (() => props.onHoverChange?.(true))}
      onMouseLeave={props.onHoverChange && (() => props.onHoverChange?.(false))}
      class={classes("group", disabledOpacity(), focusRing, shapes[props.shape ?? "line"])}
      classList={{
        [linkCursor]: props.opensUrl === true && props.disabled !== true,
        "opacity-65": detail() && props.disabled === true && !props.keepDisabledOpacity,
        "selected:bg-surface-2": highlight(),
      }}
    >
      {props.children}
    </BaseButton>
  );
}
