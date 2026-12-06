import { type JSX, type ViewRef } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { classes, focusRing } from "./styles";

type PressableShape = "line" | "row" | "inline" | "fill" | "option" | "tile" | "chip" | "mark";

export type PressableProps = {
  label: string;
  children: JSX.Element;
  expanded?: boolean;
  selected?: boolean;
  disabled?: boolean;
  shape?: PressableShape;
  highlightSelected?: boolean;
  tooltip?: JSX.Element;
  testID?: string;
  buttonRef?: (button: ViewRef) => void;
  onPress: () => void;
};

const shapes: Record<PressableShape, string> = {
  line: "self-start max-w-full rounded-sm",
  inline: "rounded-sm",
  fill: "h-full min-w-0 flex-1 flex-row items-center gap-1 rounded-sm",
  row: "w-full rounded-md transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3",
  option: "h-8 w-full shrink-0 flex-row items-center gap-2 rounded-(--radius-row) px-2.5 hover:bg-surface-2",
  tile: "size-8 items-center justify-center rounded-lg hover:bg-surface-2 selected:bg-surface-3",
  chip: "h-7 flex-row items-center rounded-(--radius-row) px-2 transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3 selected:bg-surface-3",
  mark: "h-3 w-6 justify-center pl-1",
};

export function Pressable(props: PressableProps) {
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
      class={classes("group disabled:opacity-40", focusRing, shapes[props.shape ?? "line"])}
      classList={{
        "cursor-pointer": props.disabled !== true,
        "selected:bg-surface-2": highlight(),
        "aria-expanded:opacity-100": props.expanded === true,
      }}
    >
      {props.children}
    </BaseButton>
  );
}
