import { View, type JSX, type ViewRef } from "nsh";
import { Button as BaseButton, Checkbox as BaseCheckbox } from "nsh/base";
import { failureSlot, pressing, type FailureSlot } from "./failure";
import { Icon } from "./Icon";
import { control, corner, rowSlot, type ControlSize } from "./control";
import type { IconName, MicroIconName } from "./icons";
import { isNarrow } from "./layout";
import { turn, Pop, Spinner, Swap } from "./motion";
import { classes, focusRing, floating, pressScale, rowHeld, type Tone } from "./styles";
import { Tip, type TipProps } from "./Tip";

type IconButtonVariant = "plain" | "solid" | "soft" | "tail";

export type IconButtonProps = {
  icon: IconName;
  label: string;
  description?: string;
  size?: ControlSize;
  variant?: IconButtonVariant;
  tone?: Tone;
  disabled?: boolean;
  busy?: boolean;
  selected?: boolean;
  held?: boolean;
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

const looks: Record<IconButtonVariant, string> = {
  plain: "hover:bg-surface-2 selected:bg-surface-3",
  solid: "bg-ink hover:opacity-90",
  soft: "bg-surface-2 hover:bg-surface-3",
  tail: "hover:bg-on-material/10 selected:bg-on-material/15",
};

const solidFailed = "bg-destructive/10 hover:bg-destructive/15";
const glyphBox = "group shrink-0 items-center justify-center";

export function IconButton(props: IconButtonProps) {
  const solid = () => props.variant === "solid";
  const variant = () => props.variant ?? "plain";
  const slot = rowSlot();
  const height = () => slot.height(props.size);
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
      <If when={!props.busy} else={<Spinner size={16} tone={solid() ? "on-ink" : restTone()} />}>
        <View class={turn} classList={{ "rotate-90": props.turned === true }}>
          <Icon name={glyph()} size={16} tone={solid() && !failed() ? "on-ink" : restTone()} hoverTone={solid() || props.tone || failed() ? undefined : "1"} />
        </View>
      </If>
    </Swap>
  );
  const tooltip = () => {
    const tip = props.tip;
    const reason = failed() ? failure.text() : undefined;
    if (reason) return <Tip label={reason} placement="top" />;
    if (props.tooltip !== undefined || tip === false) return props.tooltip;
    return <Tip label={props.label} detail={props.description} {...(typeof tip === "object" ? tip : {})} />;
  };
  const frame = () => classes(glyphBox, "disabled:opacity-40", focusRing, !props.opensPopup && pressScale,
    control[height()].square, shape(), look(), props.held && rowHeld);
  const shape = () => {
    if (variant() === "plain") return control[height()].corner;
    return variant() === "tail" ? corner.roundEnd : corner.round;
  };
  const hitSlop = () => slot.hitSlop(isNarrow() ? (44 - height()) / 2 : 0);
  const content = () => <If when={props.badge} else={icon()}>
    <View class="relative">
      {icon()}
      <Pop testID={props.testID ? `${props.testID}-badge` : undefined} class="absolute -right-0.5 -top-0.5 size-1.5 rounded-full bg-focus" />
    </View>
  </If>;
  return <If when={props.checked !== undefined} else={
    <BaseButton testID={props.testID} ref={(button) => props.buttonRef?.(button)}
      disabled={props.disabled} focusable={props.focusable} busy={props.busy} expanded={props.turned} selected={props.selected} accessibilityLabel={props.label}
      accessibilityDescription={failed() ? failure.text() : props.description} tooltip={tooltip()}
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

export function FloatingIconButton(props: Pick<IconButtonProps, "icon" | "label" | "testID" | "tip" | "opensPopup" | "turned" | "onPress">) {
  const tooltip = () => {
    if (props.turned) return undefined;
    return typeof props.tip === "object" ? <Tip label={props.label} {...props.tip} /> : <Tip label={props.label} />;
  };
  return (
    <BaseButton testID={props.testID} accessibilityLabel={props.label} expanded={props.turned} hitSlop={isNarrow() ? 8 : 0} onPress={props.onPress} tooltip={tooltip()}
      class={classes(glyphBox, "overflow-hidden shadow-md", focusRing, !props.opensPopup && pressScale, control[28].square, corner.round, floating)}>
      <View class="absolute inset-0 group-hover:bg-surface-2" classList={{ "bg-surface-3": props.turned === true }} />
      <Icon name={props.icon} size={16} tone={props.turned ? "1" : "3"} hoverTone="1" />
    </BaseButton>
  );
}

type BadgePlace = "top" | "bottom" | "inset";
const badgePlaces: Record<BadgePlace, string> = {
  top: `absolute -right-1.5 -top-1.5 ${corner.round}`,
  bottom: `absolute -bottom-1.5 -left-1.5 ${corner.round}`,
  inset: `absolute right-1.5 top-1.5 shadow-sm ${control[20].corner}`,
};

export function CornerBadge(props: { place: BadgePlace; children: JSX.Element }) {
  return <View class={classes("items-center justify-center bg-raised", control[20].square, badgePlaces[props.place])}>{props.children}</View>;
}

type MicroButtonProps = {
  icon: MicroIconName;
  label: string;
  round?: boolean;
  tone?: Tone;
  disabled?: boolean;
  busy?: boolean;
  failure?: FailureSlot;
  tip?: boolean | Omit<TipProps, "label">;
  testID?: string;
  onPress: () => void;
};

export function MicroButton(props: MicroButtonProps) {
  const row = rowSlot();
  const failure = props.failure ?? failureSlot();
  const failed = () => props.busy === true ? undefined : failure.text();
  const tooltip = () => {
    const reason = failed();
    if (reason) return <Tip label={reason} placement="top" />;
    return props.tip === false ? undefined : <Tip label={props.label} {...(typeof props.tip === "object" ? props.tip : {})} />;
  };
  return (
    <BaseButton testID={props.testID} disabled={props.disabled} busy={props.busy} accessibilityLabel={props.label} accessibilityDescription={failed()}
      hitSlop={isNarrow() ? row.hitSlop(12) : 0} onPress={() => pressing(failure, props.onPress)} tooltip={tooltip()}
      class={classes(glyphBox, "hover:bg-surface-3 disabled:opacity-40", focusRing, pressScale, control[20].square, props.round ? corner.round : control[20].corner)}>
      <If when={props.busy || failed()} else={<Icon name={props.icon} size={12} tone={props.tone ?? "3"} hoverTone={props.tone ? undefined : "1"} />}>
        <If when={props.busy} else={<Icon name="alert-circle" size={14} tone="destructive" />}><Spinner size={14} tone={props.tone ?? "3"} /></If>
      </If>
    </BaseButton>
  );
}
