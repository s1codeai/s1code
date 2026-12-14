import { type JSX, type ViewRef } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { classes, focusRing } from "./styles";

type PressableShape = "line" | "link" | "row" | "glyph" | "inline" | "fill" | "option" | "tile" | "emote" | "chip" | "mark" | "pillPrimary" | "pillArrow" | "rowPrimary" | "rowArrow";

export type PressableProps = {
  label: string;
  children: JSX.Element;
  expanded?: boolean;
  selected?: boolean;
  disabled?: boolean;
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
  line: "self-start max-w-full rounded-sm",
  link: "min-w-0 max-w-full shrink flex-row items-center rounded-sm",
  inline: "rounded-sm",
  glyph: "size-3.5 shrink-0 items-center justify-center rounded-[4px]",
  fill: "h-full min-w-0 flex-1 flex-row items-center gap-1 rounded-sm",
  row: "w-full rounded-md transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3",
  option: "h-8 w-full shrink-0 flex-row items-center gap-2 rounded-(--radius-row) px-2.5 hover:bg-surface-2",
  tile: "size-8 items-center justify-center rounded-lg hover:bg-surface-2 selected:bg-surface-3",
  emote: "size-7 items-center justify-center rounded-md hover:bg-surface-2 selected:bg-surface-3",
  chip: "h-7 flex-row items-center rounded-(--radius-row) px-2 transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3 selected:bg-surface-3",
  mark: "h-3 w-6 justify-center pl-1",
  pillPrimary: "min-w-0 shrink rounded-l-full transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3",
  pillArrow: "shrink-0 rounded-r-full",
  rowPrimary: "min-w-0 flex-1 rounded-l-[7px] transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3",
  rowArrow: "shrink-0 rounded-r-[7px]",
};

const split = new Set<PressableShape>(["pillPrimary", "pillArrow", "rowPrimary", "rowArrow"]);

export function Pressable(props: PressableProps) {
  const detail = () => props.shape !== undefined && split.has(props.shape);
  const disabledOpacity = () => detail() || props.keepDisabledOpacity ? "" : "disabled:opacity-40";
  const highlight = () => props.highlightSelected !== false && (props.shape === "row" || props.shape === "option");
  return (
    <BaseButton
      testID={props.testID}
      ref={(button) => props.buttonRef?.(button)}
      accessibilityLabel={props.label}
      selected={props.selected}
      disabled={props.disabled}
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
