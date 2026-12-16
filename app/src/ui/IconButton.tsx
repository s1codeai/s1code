import { View, type JSX, type ViewRef } from "nsh";
import { Button as BaseButton, Checkbox as BaseCheckbox } from "nsh/base";
import { Icon } from "./Icon";
import { iconSlot } from "./IconGroup";
import type { IconName } from "./icons";
import { isNarrow } from "./layout";
import { turn, Pop, Spinner, Swap } from "./motion";
import { boxRadius, boxSize, ChatControls, classes, focusRing, floating, referenceHover, type IconFit, type Tone } from "./styles";
import { Tip, type TipProps } from "./Tip";

type IconButtonVariant = "plain" | "solid";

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
  tooltip?: JSX.Element;
  tip?: boolean | Omit<TipProps, "label">;
  testID?: string;
  buttonRef?: (button: ViewRef) => void;
  onPress?: () => void;
  onPressDown?: () => void;
};

export type IconButtonProps = IconButtonLook & IconFit;

const looks: Record<IconButtonVariant, string> = {
  plain: "hover:bg-surface-2 active:bg-surface-3 selected:bg-surface-3",
  solid: "rounded-full bg-ink hover:opacity-85 active:opacity-75",
};

export function IconButton(props: IconButtonProps) {
  const solid = () => props.variant === "solid";
  const chat = ChatControls();
  const hoverTone = chat ? "reference" : "1";
  const look = () => chat && !solid() ? `${referenceHover} selected:bg-reference-hover` : looks[props.variant ?? "plain"];
  const slot = iconSlot();
  const size = () => props.size ?? slot.size ?? 28;
  const restTone = () => props.tone ?? (props.selected || props.checked ? "1" : "3");
  const icon = () => (
    <Swap value={props.busy ? "busy" : props.icon}>
      <If when={!props.busy} else={<Spinner size={props.iconSize ?? 16} tone={solid() ? "on-ink" : restTone()} />}>
        <View class={turn} classList={{ "rotate-90": props.turned === true }}>
          <Icon name={props.icon} size={props.iconSize ?? 16} tone={solid() ? "on-ink" : restTone()} hoverTone={solid() || props.tone ? undefined : hoverTone} />
        </View>
      </If>
    </Swap>
  );
  const tooltip = () => {
    const tip = props.tip;
    if (props.tooltip !== undefined || tip === false) return props.tooltip;
    return tip === undefined || tip === true ? <Tip label={props.label} /> : <Tip label={props.label} {...tip} />;
  };
  const frame = () => classes("group shrink-0 items-center justify-center disabled:opacity-40",
    !props.disabled && "cursor-pointer", focusRing, boxSize[size()], solid() ? "" : boxRadius[size()], look());
  const hitSlop = () => slot.hitSlop(isNarrow() ? (44 - size()) / 2 : 0);
  const content = () => <If when={props.badge} else={icon()}>
    <View class="relative">
      {icon()}
      <Pop testID={props.testID ? `${props.testID}-badge` : undefined} class="absolute -right-0.5 -top-0.5 size-1.5 rounded-full bg-focus" />
    </View>
  </If>;
  return <If when={props.checked !== undefined} else={
    <BaseButton testID={props.testID} ref={(button) => props.buttonRef?.(button)}
      disabled={props.disabled} busy={props.busy} expanded={props.turned} selected={props.selected} accessibilityLabel={props.label} tooltip={tooltip()}
      hitSlop={hitSlop()} onPress={props.onPress} onPressDown={props.onPressDown} class={frame()}>
      {content()}
    </BaseButton>
  }>
    <BaseCheckbox testID={props.testID} ref={(button) => props.buttonRef?.(button)}
      checked={props.checked} disabled={props.disabled} accessibilityLabel={props.label} tooltip={tooltip()}
      hitSlop={hitSlop()} onChange={props.onPress} class={`${frame()} checked:bg-surface-3`}
      indicatorClass="hidden">
      {content()}
    </BaseCheckbox>
  </If>;
}

export function FloatingIconButton(props: Omit<IconButtonLook, "variant">) {
  return (
    <View class={`overflow-hidden rounded-full ${floating} shadow-md`}>
      <IconButton {...props} variant="plain" />
    </View>
  );
}
