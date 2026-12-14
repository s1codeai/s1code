import { View, type JSX, type ViewRef } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { Kbd } from "./Kbd";
import { ease, Spinner, Swap } from "./motion";
import { isNarrow } from "./layout";
import { classes, focusRing } from "./styles";
import { Txt } from "./Txt";

export type ButtonVariant = "solid" | "ghost" | "outline" | "danger";
export type ButtonSize = "regular" | "small";

export type ButtonProps = {
  label: string;
  variant?: ButtonVariant;
  size?: ButtonSize;
  icon?: IconName;
  trailing?: JSX.Element;
  keys?: string;
  wrap?: boolean;
  disabled?: boolean;
  selected?: boolean;
  busy?: boolean;
  turned?: boolean;
  buttonRef?: (button: ViewRef) => void;
  testID?: string;
  accessibilityLabel?: string;
  onPress?: () => void;
};

const looks: Record<ButtonVariant, string> = {
  solid: "bg-ink hover:opacity-90 active:opacity-75",
  danger: "bg-destructive-fill/90 hover:bg-destructive-fill/95 active:bg-destructive-fill",
  ghost: "hover:bg-surface-2 active:bg-surface-3 selected:bg-surface-3",
  outline: "border border-line-2 bg-raised hover:bg-surface-2 active:bg-surface-3 selected:bg-surface-3",
};

const pads: Record<ButtonVariant, string> = { solid: "px-3.5", danger: "px-3.5", ghost: "px-2.5", outline: "px-3" };

const sizes: Record<ButtonSize, (variant: ButtonVariant) => string> = {
  regular: (variant) => `rounded-(--radius-row) ${pads[variant]}`,
  small: () => "rounded-(--radius-compact) px-2",
};

export function Button(props: ButtonProps) {
  const variant = () => props.variant ?? "ghost";
  const filled = () => variant() === "solid" || variant() === "danger";
  const overlaid = () => props.busy === true && !props.icon;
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
      class={classes("group flex-row items-center justify-center gap-1.5 transition-colors duration-100 disabled:opacity-40", focusRing, looks[variant()], sizes[props.size ?? "regular"](variant()))}
      classList={{
        "cursor-pointer": props.disabled !== true,
        "h-7 shrink-0": !props.wrap && props.size !== "small",
        "h-6 shrink-0": !props.wrap && props.size === "small",
        "min-h-7 min-w-0 max-w-full shrink py-1 text-center": props.wrap === true,
      }}
    >
      <If when={props.icon}>
        {(name) => (
          <Swap value={props.busy ? "busy" : name()} kind={(next) => (next === "busy" ? "fade" : "pop")}>
            <If when={!props.busy} else={<Spinner tone={filled() ? "on-ink" : "3"} />}>
              <View class={`transition-transform ${ease.snap}`} classList={{ "rotate-90": props.turned === true }}>
                <Icon name={name()} size={14} tone={filled() ? "on-ink" : "3"} hoverTone={filled() ? undefined : "1"} />
              </View>
            </If>
          </Swap>
        )}
      </If>
      <View class="relative items-center justify-center" classList={{ "min-w-0 shrink": props.wrap === true }}>
        <View class="transition-opacity duration-100" classList={{ "opacity-0": overlaid(), "min-w-0 shrink": props.wrap === true }}>
          <Txt shrink={props.wrap} size={props.size === "small" ? "small" : "ui"} weight={filled() ? "medium" : "normal"}
            tone={filled() ? "on-ink" : "2"} hoverTone={filled() ? undefined : "1"}>
            {props.label}
          </Txt>
        </View>
        <If when={overlaid()}>
          <View class="absolute inset-0 items-center justify-center">
            <Spinner tone={filled() ? "on-ink" : "3"} />
          </View>
        </If>
      </View>
      {props.trailing}
      <If when={isNarrow() ? undefined : props.keys}>
        {(keys) => <View class="-mr-1 pl-0.5"><Kbd keys={keys()} tone={filled() ? "on-ink" : "default"} /></View>}
      </If>
    </BaseButton>
  );
}
