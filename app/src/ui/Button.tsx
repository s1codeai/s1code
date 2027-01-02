import { signal, View, type JSX, type ViewRef } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { Kbd } from "./Kbd";
import { turn, Spinner, Swap } from "./motion";
import { isNarrow } from "./layout";
import { failureSlot, pressing } from "./failure";
import { besideIcon, control, corner, rowSlot, type ControlSize } from "./control";
import { classes, focusRing, pressScale, type Tone } from "./styles";
import { ClipText, Tip } from "./Tip";
import { Txt } from "./Txt";
import { Widest } from "./Widest";

export type ButtonVariant = "solid" | "soft" | "ghost" | "outline" | "dangerOutline" | "danger" | "update";

export type ButtonProps = {
  label: string;
  labels?: readonly string[];
  variant?: ButtonVariant;
  size?: ControlSize;
  icon?: IconName;
  trailing?: JSX.Element;
  keys?: string;
  wrap?: boolean;
  cut?: boolean;
  fill?: boolean;
  steady?: boolean;
  disabled?: boolean;
  selected?: boolean;
  busy?: boolean;
  failed?: string;
  round?: boolean;
  quiet?: "3" | "4";
  strong?: boolean;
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
  dangerOutline: "border border-destructive/25 bg-raised hover:bg-destructive/10",
  danger: "bg-destructive-fill/90 hover:bg-destructive-fill/95",
  soft: "bg-surface-2 hover:bg-surface-3",
  ghost: "hover:bg-surface-2 selected:bg-surface-3",
  outline: "border border-line-2 bg-raised hover:bg-surface-2 selected:bg-surface-3",
};

const failedLook = "bg-destructive/10 hover:bg-destructive/15";

export function Button(props: ButtonProps) {
  const variant = () => props.variant ?? "ghost";
  const filled = () => variant() === "solid" || variant() === "danger" || variant() === "update";
  const row = rowSlot();
  const height = () => row.height(props.size);
  const small = () => height() === 24;
  const slot = failureSlot();
  const asked = signal(false);
  const clipped = signal(false);
  const reason = () => props.failed ?? slot.text();
  const overlaid = () => props.busy === true && !icon();
  const failed = () => reason() !== undefined && props.busy !== true;
  const locked = () => props.labels !== undefined;
  const icon = () => failed() && (props.icon !== undefined || !locked()) ? "alert-circle" : props.icon;
  const tone = (): Tone => {
    if (failed() || variant() === "dangerOutline") return "destructive";
    if (variant() === "update") return "on-material";
    if (props.strong) return "1";
    return filled() ? "on-ink" : props.quiet ?? "2";
  };
  const heavy = () => filled() || props.strong === true;
  const pad = () => {
    const spec = control[height()];
    if (icon()) return spec.iconPad;
    return props.trailing ? spec.trailPad : spec.pad;
  };
  const colored = () => filled() || failed() || variant() === "dangerOutline";
  const iconTone = (): Tone => colored() || props.strong ? tone() : props.quiet ?? "3";
  const text = () => {
    const look = { size: small() ? "small" : "ui", weight: heavy() ? "medium" : "normal", tone: tone(), hoverTone: colored() ? undefined : "1" } as const;
    return (
      <If when={props.cut} else={<Txt shrink={props.wrap} {...look}>{props.label}</Txt>}>
        <ClipText text={props.label} middle probe={asked()} onClip={clipped.set} {...look} />
      </If>
    );
  };
  const tip = () => {
    if (failed()) return <Tip label={reason() ?? ""} placement="top" />;
    return props.tooltip ?? (props.cut ? <Tip label={props.label} placement="top" shown={[props.label]} clipped={clipped()} onOpenChange={asked.set} /> : undefined);
  };
  const face = () => (
    <>
      <If when={icon()}>
        {(name) => (
          <Swap value={props.busy ? "busy" : name()}>
            <If when={!props.busy} else={<Spinner size={besideIcon[height()]} tone={iconTone()} />}>
              <View class={turn} classList={{ "rotate-90": props.turned === true }}>
                <Icon name={name()} size={besideIcon[height()]} tone={iconTone()} hoverTone={colored() ? undefined : "1"} />
              </View>
            </If>
          </Swap>
        )}
      </If>
      <View class="relative items-center justify-center" classList={{ "min-w-0 shrink": props.wrap === true || props.cut === true }}>
        <View class="transition-opacity duration-100" classList={{ "opacity-0": overlaid(), "min-w-0 shrink": props.wrap === true || props.cut === true }}>
          {text()}
        </View>
        <If when={overlaid()}>
          <View class="absolute inset-0 items-center justify-center">
            <Spinner tone={iconTone()} />
          </View>
        </If>
      </View>
    </>
  );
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
      tooltip={tip()}
      hitSlop={isNarrow() ? 8 : 0}
      onPress={props.onPress ? () => pressing(slot, () => props.onPress?.()) : undefined}
      class={classes("group flex-row items-center justify-center gap-1.5", !props.steady && "disabled:opacity-40", focusRing, !props.opensPopup && pressScale, failed() ? failedLook : looks[variant()], pad(), props.round ? corner.round : control[height()].corner)}
      classList={{
        [control[28].height]: !props.wrap && !small(),
        [control[24].height]: !props.wrap && small(),
        "shrink-0": !props.wrap && !props.cut,
        "min-w-0 max-w-55 shrink": props.cut === true,
        "min-w-0 flex-1": props.fill === true,
        [`${control[28].min} min-w-0 max-w-full shrink py-1 text-center`]: props.wrap === true,
      }}
    >
      <If when={props.labels} else={face()}>
        {(labels) => (
          <Widest texts={labels()} align="center" lead={icon() ? besideIcon[height()] : undefined} size={small() ? "small" : "ui"} weight={heavy() ? "medium" : "normal"}>
            <View class="flex-row items-center justify-center gap-1.5">{face()}</View>
          </Widest>
        )}
      </If>
      {props.trailing}
      <If when={isNarrow() ? undefined : props.keys}>
        {(keys) => <View class="pl-0.5" classList={{ "-mr-2": !small(), "-mr-1.5": small() }}><Kbd keys={keys()} tone={filled() ? "on-ink" : "default"} /></View>}
      </If>
    </BaseButton>
  );
}
