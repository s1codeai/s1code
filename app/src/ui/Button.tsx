import { View, type JSX } from "nsh";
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
  disabled?: boolean;
  selected?: boolean;
  busy?: boolean;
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
      accessibilityLabel={props.accessibilityLabel ?? props.label}
      hitSlop={isNarrow() ? 8 : 0}
      onPress={props.onPress}
      class="group h-7 shrink-0 flex-row items-center justify-center gap-1.5 rounded-full transition-colors duration-100 focus-visible:ring-2 focus-visible:ring-focus disabled:opacity-40"
      classList={{
        "bg-ink px-3.5 hover:opacity-90 active:opacity-75": variant() === "solid",
        "bg-destructive px-3.5 hover:opacity-90 active:opacity-75": variant() === "danger",
        "px-2.5 hover:bg-surface-2 active:bg-surface-3 selected:bg-surface-3": variant() === "ghost",
        "border border-line-2 bg-raised px-3 hover:bg-surface-1 active:bg-surface-2 selected:bg-surface-2": variant() === "outline",
      }}
    >
      <If when={props.icon}>
        {(name) => <Icon name={name()} size={14} tone={filled() ? "on-ink" : "3"} hoverTone={filled() ? undefined : "1"} />}
      </If>
      <Txt weight={filled() ? "medium" : "normal"} tone={filled() ? "on-ink" : "2"} hoverTone={filled() ? undefined : "1"}>
        {props.label}
      </Txt>
      {props.trailing}
    </BaseButton>
  );
}

export type ChipProps = {
  children: JSX.Element;
  testID?: string;
  accessibilityLabel: string;
  disabled?: boolean;
  selected?: boolean;
  onPress?: () => void;
};

export function Chip(props: ChipProps) {
  return (
    <BaseButton
      testID={props.testID}
      disabled={props.disabled}
      selected={props.selected}
      accessibilityLabel={props.accessibilityLabel}
      hitSlop={isNarrow() ? 8 : 0}
      onPress={props.onPress}
      class="group h-7 shrink-0 flex-row items-center gap-1.5 rounded-full border border-line-2 bg-raised px-3 transition-colors duration-100 hover:bg-surface-1 active:bg-surface-2 selected:bg-surface-2 focus-visible:ring-2 focus-visible:ring-focus disabled:opacity-40"
    >
      <View class="flex-row items-center gap-1.5">{props.children}</View>
    </BaseButton>
  );
}
