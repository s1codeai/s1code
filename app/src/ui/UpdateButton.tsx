import { createMotion, signal, token, View, type JSX, type ViewRef } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { isNarrow } from "./layout";
import { motionEnabled, ProgressRing, Swap } from "./motion";
import { focusRing } from "./styles";
import { Txt } from "./Txt";

function Confirmation() {
  const ring = createMotion({ enter: { duration: 510, easing: "easeOut", keyframes: { opacity: [0.65, 0], scale: [0.95, 1.85] } } });
  return (
    <If when={motionEnabled()}>
      <View class="pointer-events-none absolute inset-0 rounded-full border-2 border-focus" style={ring.style} />
    </If>
  );
}

function Caption(props: { text: string; joined: boolean; failed: boolean }) {
  const motion = createMotion({ enter: { duration: 160, easing: "easeOut", keyframes: { opacity: [0, 1], translateX: [8, 0] } } });
  return (
    <View testID="updates-action-label" class="h-7 min-w-0 shrink justify-center rounded-full pl-2.5" style={motion.style}
      classList={{ "pr-2.5": !props.joined, "bg-update-fill": !props.joined && !props.failed, "bg-update-error-fill": props.failed }}>
      <Txt size="small" weight="medium" tone="on-material" lines={1}>{props.text}</Txt>
    </View>
  );
}

export function UpdateButton(props: {
  label: string;
  detail: string;
  tooltip?: JSX.Element;
  icon: IconName;
  ready: boolean;
  failed: boolean;
  active: boolean;
  completed: boolean;
  percent?: number;
  buttonRef: (view: ViewRef) => void;
  onPress: () => void;
}) {
  const over = signal(false);
  const joined = () => props.active || props.completed;
  const expanded = () => over() || joined() || props.ready || props.failed;
  return (
    <BaseButton
      ref={props.buttonRef}
      testID="sidebar-updates"
      accessibilityLabel={props.active ? props.detail : props.label}
      accessibilityDescription={props.detail}
      tooltip={props.tooltip}
      hitSlop={isNarrow() ? 8 : 0}
      onMouseEnter={() => over.set(true)}
      onMouseLeave={() => over.set(false)}
      onPress={props.onPress}
      disabled={props.completed}
      class={`group relative h-7 max-w-[164px] flex-row items-center rounded-full active:opacity-80 ${focusRing}`}
      classList={{ "gap-1": !joined(), "bg-update-fill": joined(), "cursor-pointer": !props.completed }}
    >
      <If when={props.completed}><Confirmation /></If>
      <If when={expanded()}>
        <Caption text={props.label} joined={joined()} failed={props.failed} />
      </If>
      <View class="relative size-7 shrink-0 items-center justify-center rounded-full"
        classList={{ "bg-update-fill": !props.failed, "bg-update-error-fill": props.failed }}>
        <If when={props.active} else={
          <Swap value={props.icon}><Icon name={props.icon} size={16} tone="on-material" /></Swap>
        }>
          <ProgressRing testID="updates-button-progress" percent={props.percent} stroke={token("on-material")} />
        </If>
      </View>
    </BaseButton>
  );
}
