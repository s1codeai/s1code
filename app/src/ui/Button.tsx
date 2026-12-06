import { type JSX, type ViewRef } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { isNarrow } from "./layout";
import { Txt } from "./Txt";

export type ButtonVariant = "solid" | "ghost" | "outline" | "danger";

export type ButtonProps = {
  label: string;
  variant?: ButtonVariant;
  icon?: IconName;
  trailing?: JSX.Element;
  wrap?: boolean;
  disabled?: boolean;
  selected?: boolean;
  busy?: boolean;
  buttonRef?: (button: ViewRef) => void;
  testID?: string;
  accessibilityLabel?: string;
  onPress?: () => void;
};

export function Button(props: ButtonProps) {
  const variant = () => props.variant ?? "ghost";
  const filled = () => variant() === "solid" || variant() === "danger";
  return (
    <BaseButton
      testID={props.testID}
      disabled={props.disabled}
      selected={props.selected}
      busy={props.busy}
      ref={props.buttonRef}
      accessibilityLabel={props.accessibilityLabel ?? props.label}
      hitSlop={isNarrow() ? 8 : 0}
      onPress={props.onPress}
      class="group flex-row items-center justify-center gap-1.5 rounded-full transition-colors duration-100 focus-visible:ring-2 focus-visible:ring-focus disabled:opacity-40"
      classList={{
        "cursor-pointer": props.disabled !== true,
        "h-7 shrink-0": !props.wrap,
        "min-h-7 min-w-0 max-w-full shrink py-1 text-center": props.wrap === true,
        "bg-ink px-3.5 hover:opacity-90 active:opacity-75": variant() === "solid",
        "bg-destructive-fill/90 px-3.5 hover:bg-destructive-fill/95 active:bg-destructive-fill": variant() === "danger",
        "px-2.5 hover:bg-surface-2 active:bg-surface-3 selected:bg-surface-3": variant() === "ghost",
        "border border-line-2 bg-raised px-3 hover:bg-surface-1 active:bg-surface-2 selected:bg-surface-2": variant() === "outline",
      }}
    >
      <If when={props.icon}>
        {(name) => <Icon name={name()} size={14} tone={filled() ? "on-ink" : "3"} hoverTone={filled() ? undefined : "1"} />}
      </If>
      <Txt shrink={props.wrap} weight={filled() ? "medium" : "normal"} tone={filled() ? "on-ink" : "2"} hoverTone={filled() ? undefined : "1"}>
        {props.label}
      </Txt>
      {props.trailing}
    </BaseButton>
  );
}
