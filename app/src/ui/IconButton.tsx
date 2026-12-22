import { View, type JSX, type ViewRef } from "nsh";
import { Button as BaseButton, Checkbox as BaseCheckbox } from "nsh/base";
import { failureSlot, pressing, type FailureSlot } from "./failure";
import { Icon } from "./Icon";
import { iconSlot } from "./IconGroup";
import type { IconName } from "./icons";
import { isNarrow } from "./layout";
import { turn, Pop, Spinner, Swap } from "./motion";
import { boxRadius, boxSize, classes, focusRing, floating, pressScale, type IconFit, type Tone } from "./styles";
import { Tip, type TipProps } from "./Tip";

type IconButtonVariant = "plain" | "solid" | "soft";

type IconButtonLook = {
  icon: IconName;
  label: string;
  variant?: IconButtonVariant;
  tone?: Tone;
  disabled?: boolean;
  busy?: boolean;
  selected?: boolean;
  checked?: boolean;
  badge?: boolean;
  turned?: boolean;
  opensPopup?: boolean;
  focusable?: boolean;
  tooltip?: JSX.Element;
  tip?: boolean | Omit<TipProps, "label">;
  failure?: FailureSlot;
  testID?: string;
  buttonRef?: (button: ViewRef) => void;
  onPress?: () => void;
  onPressDown?: () => void;
};

export type IconButtonProps = IconButtonLook & IconFit;

const looks: Record<IconButtonVariant, string> = {
  plain: "hover:bg-surface-2 selected:bg-surface-3",
  solid: "rounded-full bg-ink hover:opacity-85",
  soft: "rounded-full bg-surface-2 hover:bg-surface-3",
};

const solidFailed = "rounded-full bg-destructive/10 hover:bg-destructive/15";

export function IconButton(props: IconButtonProps) {
  const solid = () => props.variant === "solid";
  const variant = () => props.variant ?? "plain";
  const slot = iconSlot();
  const size = () => props.size ?? slot.size ?? 28;
  const failure = props.failure ?? failureSlot();
  const failed = () => failure.text() !== undefined && props.busy !== true;
  const look = () => solid() && failed() ? solidFailed : looks[variant()];
  const restTone = (): Tone => {
    if (failed()) return "destructive";
    return props.tone ?? (props.selected || props.checked ? "1" : "3");
  };
  const glyph = (): IconName => failed() ? "alert-circle" : props.icon;
  const press = () => pressing(failure, () => props.onPress?.());
  const icon = () => (
    <Swap value={props.busy ? "busy" : glyph()}>
      <If when={!props.busy} else={<Spinner size={props.iconSize ?? 16} tone={solid() ? "on-ink" : restTone()} />}>
        <View class={turn} classList={{ "rotate-90": props.turned === true }}>
          <Icon name={glyph()} size={props.iconSize ?? 16} tone={solid() && !failed() ? "on-ink" : restTone()} hoverTone={solid() || props.tone || failed() ? undefined : "1"} />
        </View>
      </If>
    </Swap>
  );
  const tooltip = () => {
    const tip = props.tip;
    const reason = failed() ? failure.text() : undefined;
    if (reason) return <Tip label={reason} placement="top" />;
    if (props.tooltip !== undefined || tip === false) return props.tooltip;
    return tip === undefined || tip === true ? <Tip label={props.label} /> : <Tip label={props.label} {...tip} />;
  };
  const frame = () => classes("group shrink-0 items-center justify-center disabled:opacity-40",
    focusRing, !props.opensPopup && pressScale, boxSize[size()], variant() === "plain" && boxRadius[size()], look());
  const hitSlop = () => slot.hitSlop(isNarrow() ? (44 - size()) / 2 : 0);
  const content = () => <If when={props.badge} else={icon()}>
    <View class="relative">
      {icon()}
      <Pop testID={props.testID ? `${props.testID}-badge` : undefined} class="absolute -right-0.5 -top-0.5 size-1.5 rounded-full bg-focus" />
    </View>
  </If>;
  return <If when={props.checked !== undefined} else={
    <BaseButton testID={props.testID} ref={(button) => props.buttonRef?.(button)}
      disabled={props.disabled} focusable={props.focusable} busy={props.busy} expanded={props.turned} selected={props.selected} accessibilityLabel={props.label}
      accessibilityDescription={failed() ? failure.text() : undefined} tooltip={tooltip()}
      hitSlop={hitSlop()} onPress={props.onPress ? press : undefined} onPressDown={props.onPressDown} class={frame()}>
      {content()}
    </BaseButton>
  }>
    <BaseCheckbox testID={props.testID} ref={(button) => props.buttonRef?.(button)}
      checked={props.checked} disabled={props.disabled} accessibilityLabel={props.label} tooltip={tooltip()}
      hitSlop={hitSlop()} onChange={press} class={`${frame()} checked:bg-surface-3`}
      indicatorClass="hidden">
      {content()}
    </BaseCheckbox>
  </If>;
}

export function FloatingIconButton(props: Omit<IconButtonLook, "variant">) {
  return (
    <View class={`overflow-hidden rounded-full ${floating} shadow-md`}>
      <IconButton {...props} size={26} variant="plain" />
    </View>
  );
}
