import { View, type JSX, type ViewRef } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { Kbd } from "./Kbd";
import { turn, Spinner, Swap } from "./motion";
import { isNarrow } from "./layout";
import { failureSlot, pressing } from "./failure";
import { classes, focusRing, pressScale, type Tone } from "./styles";
import { Tip } from "./Tip";
import { Txt } from "./Txt";

export type ButtonVariant = "solid" | "ghost" | "outline" | "danger" | "update";
export type ButtonSize = "regular" | "small";

export type ButtonProps = {
  label: string;
  labels?: readonly string[];
  variant?: ButtonVariant;
  size?: ButtonSize;
  icon?: IconName;
  trailing?: JSX.Element;
  keys?: string;
  wrap?: boolean;
  fill?: boolean;
  steady?: boolean;
  disabled?: boolean;
  selected?: boolean;
  busy?: boolean;
  failed?: string;
  round?: boolean;
  turned?: boolean;
  opensPopup?: boolean;
  buttonRef?: (button: ViewRef) => void;
  testID?: string;
  accessibilityLabel?: string;
  tooltip?: JSX.Element;
  onPress?: () => void;
};

const looks: Record<ButtonVariant, string> = {
  solid: "bg-ink hover:opacity-90",
  update: "bg-update-fill hover:opacity-90",
  danger: "bg-destructive-fill/90 hover:bg-destructive-fill/95",
  ghost: "hover:bg-surface-2 selected:bg-surface-3",
  outline: "border border-line-2 bg-raised hover:bg-surface-2 selected:bg-surface-3",
};

const failedLook = "bg-destructive/10 hover:bg-destructive/15";

const pads: Record<ButtonVariant, string> = { solid: "px-3.5", update: "px-3.5", danger: "px-3.5", ghost: "px-2.5", outline: "px-3" };

const sizes: Record<ButtonSize, (variant: ButtonVariant, round: boolean) => string> = {
  regular: (variant, round) => `${round ? "rounded-full" : "rounded-(--radius-row)"} ${pads[variant]}`,
  small: (_, round) => `${round ? "rounded-full" : "rounded-(--radius-compact)"} px-2`,
};

export function Button(props: ButtonProps) {
  const variant = () => props.variant ?? "ghost";
  const filled = () => variant() === "solid" || variant() === "danger" || variant() === "update";
  const slot = failureSlot();
  const reason = () => props.failed ?? slot.text();
  const overlaid = () => props.busy === true && !icon();
  const failed = () => reason() !== undefined && props.busy !== true;
  const locked = () => props.labels !== undefined;
  const icon = () => failed() && (props.icon !== undefined || !locked()) ? "alert-circle" : props.icon;
  const tone = (): Tone => {
    if (failed()) return "destructive";
    if (variant() === "update") return "on-material";
    return filled() ? "on-ink" : "2";
  };
  const iconTone = (): Tone => failed() || filled() ? tone() : "3";
  return (
    <BaseButton
      testID={props.testID}
      disabled={props.disabled}
      selected={props.selected}
      busy={props.busy}
      expanded={props.turned}
      ref={props.buttonRef}
      accessibilityLabel={props.accessibilityLabel ?? props.label}
      accessibilityDescription={reason()}
      tooltip={failed() ? <Tip label={reason() ?? ""} placement="top" /> : props.tooltip}
      hitSlop={isNarrow() ? 8 : 0}
      onPress={props.onPress ? () => pressing(slot, () => props.onPress?.()) : undefined}
      class={classes("group flex-row items-center justify-center gap-1.5", !props.steady && "disabled:opacity-40", focusRing, !props.opensPopup && pressScale, failed() ? failedLook : looks[variant()], sizes[props.size ?? "regular"](variant(), props.round === true))}
      classList={{
        "h-7 shrink-0": !props.wrap && props.size !== "small",
        "h-6 shrink-0": !props.wrap && props.size === "small",
        "min-w-0 flex-1": props.fill === true,
        "min-h-7 min-w-0 max-w-full shrink py-1 text-center": props.wrap === true,
      }}
    >
      <If when={icon()}>
        {(name) => (
          <Swap value={props.busy ? "busy" : name()}>
            <If when={!props.busy} else={<Spinner tone={iconTone()} />}>
              <View class={turn} classList={{ "rotate-90": props.turned === true }}>
                <Icon name={name()} size={14} tone={iconTone()} hoverTone={filled() || failed() ? undefined : "1"} />
              </View>
            </If>
          </Swap>
        )}
      </If>
      <View class="relative items-center justify-center" classList={{ "min-w-0 shrink": props.wrap === true }}>
        <View class="transition-opacity duration-100" classList={{ "opacity-0": overlaid(), "min-w-0 shrink": props.wrap === true }}>
          <Txt shrink={props.wrap} size={props.size === "small" ? "small" : "ui"} weight={filled() ? "medium" : "normal"}
            tone={tone()} hoverTone={filled() || failed() ? undefined : "1"}>
            {props.label}
          </Txt>
        </View>
        <Each of={props.labels ?? []}>
          {(label) => (
            <View class="h-0 overflow-hidden opacity-0" importantForAccessibility="no-hide-descendants">
              <Txt size={props.size === "small" ? "small" : "ui"} weight={filled() ? "medium" : "normal"}>{label()}</Txt>
            </View>
          )}
        </Each>
        <If when={overlaid()}>
          <View class="absolute inset-0 items-center justify-center">
            <Spinner tone={iconTone()} />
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
