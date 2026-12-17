import { Toggle } from "nsh/base";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { contextTriggerFrame } from "./Menu";
import { CapsuleControls, classes, focusRing } from "./styles";
import { Tip } from "./Tip";
import { Txt } from "./Txt";

export function ContextToggle(props: {
  icon: IconName;
  label: string;
  pressed: boolean;
  disabled?: boolean;
  tip?: string;
  testID?: string;
  onChange: (pressed: boolean) => void;
}) {
  const capsule = CapsuleControls();
  return (
    <Toggle
      testID={props.testID}
      pressed={props.pressed}
      disabled={props.disabled}
      accessibilityLabel={props.label}
      tooltip={props.tip ? <Tip label={props.tip} placement="top" /> : undefined}
      class={classes("group shrink-0 border border-line-2 disabled:opacity-40", contextTriggerFrame(capsule), focusRing,
        "aria-pressed:border-transparent aria-pressed:bg-surface-3")}
      classList={{ "cursor-pointer hover:bg-surface-2": props.disabled !== true }}
      onChange={(event) => props.onChange(event.pressed)}
    >
      <Icon name={props.icon} size={14} tone={props.pressed ? "1" : "3"} />
      <Txt size="small" tone={props.pressed ? "1" : "3"} lines={1}>{props.label}</Txt>
    </Toggle>
  );
}
