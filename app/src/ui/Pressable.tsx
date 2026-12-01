import { type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";

export type PressableProps = {
  label: string;
  children: JSX.Element;
  expanded?: boolean;
  selected?: boolean;
  disabled?: boolean;
  shape?: "line" | "row" | "inline" | "fill";
  highlightSelected?: boolean;
  testID?: string;
  onPress: () => void;
};

export function Pressable(props: PressableProps) {
  return (
    <BaseButton
      testID={props.testID}
      accessibilityLabel={props.label}
      selected={props.selected}
      disabled={props.disabled}
      onPress={props.onPress}
      class="group focus-visible:ring-2 focus-visible:ring-focus disabled:opacity-40"
      classList={{
        "self-start max-w-full rounded-sm": props.shape === undefined || props.shape === "line",
        "rounded-sm": props.shape === "inline",
        "h-full min-w-0 flex-1 flex-row items-center gap-1 rounded-sm": props.shape === "fill",
        "w-full rounded-md transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3": props.shape === "row",
        "selected:bg-surface-2": props.shape === "row" && props.highlightSelected !== false,
        "aria-expanded:opacity-100": props.expanded === true,
      }}
    >
      {props.children}
    </BaseButton>
  );
}
