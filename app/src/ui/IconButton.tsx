import { View, type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { isNarrow } from "./layout";

export type IconButtonProps = {
  icon: IconName;
  label: string;
  variant?: "plain" | "round" | "solid";
  size?: 24 | 26 | 28;
  iconSize?: 14 | 16 | 18;
  disabled?: boolean;
  selected?: boolean;
  tooltip?: JSX.Element;
  testID?: string;
  onPress?: () => void;
};

export function IconButton(props: IconButtonProps) {
  const variant = () => props.variant ?? "plain";
  const size = () => props.size ?? 28;
  return (
    <BaseButton
      testID={props.testID}
      disabled={props.disabled}
      selected={props.selected}
      accessibilityLabel={props.label}
      tooltip={props.tooltip}
      hitSlop={isNarrow() ? (44 - size()) / 2 : 0}
      onPress={props.onPress}
      class="group shrink-0 items-center justify-center transition-colors duration-100 focus-visible:ring-2 focus-visible:ring-focus disabled:opacity-40"
      classList={{
        "size-7": size() === 28,
        "size-[26px]": size() === 26,
        "size-6": size() === 24,
        "rounded-(--radius-row) hover:bg-surface-2 active:bg-surface-3 selected:bg-surface-3": variant() === "plain",
        "rounded-full bg-surface-3 hover:bg-surface-4 active:bg-surface-4": variant() === "round",
        "rounded-full bg-ink hover:opacity-85 active:opacity-75": variant() === "solid",
      }}
    >
      <Icon
        name={props.icon}
        size={props.iconSize ?? 16}
        tone={variant() === "solid" ? "on-ink" : variant() === "round" ? "2" : props.selected ? "1" : "3"}
        hoverTone={variant() === "solid" ? undefined : "1"}
      />
    </BaseButton>
  );
}

export function FloatingIconButton(props: Omit<IconButtonProps, "variant" | "size">) {
  return (
    <View class="overflow-hidden rounded-full border border-line-1 bg-raised shadow-md">
      <IconButton {...props} variant="plain" />
    </View>
  );
}
