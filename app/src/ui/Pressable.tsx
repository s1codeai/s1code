import { type JSX, type ViewRef } from "nsh";
import { Button as BaseButton } from "nsh/base";

export type PressableProps = {
  label: string;
  children: JSX.Element;
  expanded?: boolean;
  selected?: boolean;
  disabled?: boolean;
  shape?: "line" | "row" | "inline" | "fill" | "option" | "tile" | "chip" | "mark";
  highlightSelected?: boolean;
  tooltip?: JSX.Element;
  testID?: string;
  buttonRef?: (button: ViewRef) => void;
  onPress: () => void;
};

export function Pressable(props: PressableProps) {
  const highlight = () => props.highlightSelected !== false;
  return (
    <BaseButton
      testID={props.testID}
      ref={(button) => props.buttonRef?.(button)}
      accessibilityLabel={props.label}
      selected={props.selected}
      disabled={props.disabled}
      tooltip={props.tooltip}
      onPress={props.onPress}
      class="group focus-visible:ring-2 focus-visible:ring-focus disabled:opacity-40"
      classList={{
        "cursor-pointer": props.disabled !== true,
        "self-start max-w-full rounded-sm": props.shape === undefined || props.shape === "line",
        "rounded-sm": props.shape === "inline",
        "h-full min-w-0 flex-1 flex-row items-center gap-1 rounded-sm": props.shape === "fill",
        "w-full rounded-md transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3": props.shape === "row",
        "selected:bg-surface-2": (props.shape === "row" || props.shape === "option") && highlight(),
        "h-8 w-full shrink-0 flex-row items-center gap-2 rounded-(--radius-row) px-2.5 hover:bg-surface-2": props.shape === "option",
        "size-8 items-center justify-center rounded-lg hover:bg-surface-2 selected:bg-surface-3": props.shape === "tile",
        "h-7 flex-row items-center rounded-(--radius-row) px-2 transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3 selected:bg-surface-3":
          props.shape === "chip",
        "h-3 w-6 justify-center pl-1": props.shape === "mark",
        "aria-expanded:opacity-100": props.expanded === true,
      }}
    >
      {props.children}
    </BaseButton>
  );
}
