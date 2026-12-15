import { type JSX, type ViewRef } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { classes, focusRing } from "./styles";

type PressableShape = "media" | "line" | "link" | "row" | "band" | "glyph" | "inline" | "fill" | "option" | "tile" | "dock" | "reel" | "round" | "knob" | "emote" | "chip" | "mark" | "buttonPrimary" | "buttonArrow" | "rowPrimary" | "rowArrow";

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
  inline: "rounded-(--radius-glyph)",
  glyph: "size-3.5 shrink-0 items-center justify-center rounded-(--radius-glyph)",
  fill: "h-full min-w-0 flex-1 flex-row items-center gap-1 rounded-(--radius-glyph)",
  row: "w-full rounded-(--radius-row) transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3",
  band: "w-full transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3",
  option: "h-8 w-full shrink-0 flex-row items-center gap-2 rounded-(--radius-row) px-2.5 hover:bg-surface-2",
  tile: "size-8 items-center justify-center rounded-(--radius-row) hover:bg-surface-2 selected:bg-surface-3",
  dock: "relative h-full min-w-0 flex-1 flex-row items-center justify-center gap-1.5 rounded-(--radius-card)",
  round: "size-6 shrink-0 items-center justify-center rounded-full",
  knob: "size-7 shrink-0 items-center justify-center rounded-full bg-surface-3 transition-colors duration-200 hover:bg-surface-4 selected:bg-knob",
  reel: "h-full shrink-0 flex-row items-center gap-[7px] px-[13px]",
  emote: "size-7 items-center justify-center rounded-(--radius-row) hover:bg-surface-2 selected:bg-surface-3",
  chip: "h-7 flex-row items-center rounded-(--radius-row) px-2 transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3 selected:bg-surface-3",
  mark: "h-3 w-6 justify-center pl-1",
  buttonPrimary: "min-w-0 shrink rounded-l-(--radius-row) transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3",
  buttonArrow: "shrink-0 rounded-r-(--radius-row)",
  rowPrimary: "min-w-0 flex-1 rounded-l-(--radius-row) transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3",
  rowArrow: "shrink-0 rounded-r-(--radius-row)",
};

const split = new Set<PressableShape>(["buttonPrimary", "buttonArrow", "rowPrimary", "rowArrow"]);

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
      disabled={props.disabled}
      focusable={props.focusable}
      tooltip={props.tooltip}
      onPress={props.onPress}
      onPressDown={props.onPressDown}
      onMouseEnter={props.onHoverChange && (() => props.onHoverChange?.(true))}
      onMouseLeave={props.onHoverChange && (() => props.onHoverChange?.(false))}
      class={classes("group", disabledOpacity(), focusRing, detail() && "ring-inset ring-offset-1", shapes[props.shape ?? "line"])}
      classList={{
        "cursor-pointer": props.disabled !== true,
        "opacity-65": detail() && props.disabled === true && !props.keepDisabledOpacity,
        "selected:bg-surface-2": highlight(),
        "aria-expanded:opacity-100": props.expanded === true,
      }}
    >
      {props.children}
    </BaseButton>
  );
}
