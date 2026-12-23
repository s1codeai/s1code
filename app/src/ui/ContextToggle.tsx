import { View } from "nsh";
import { Toggle } from "nsh/base";
import { corner } from "./control";
import { Icon } from "./Icon";
import { contextTriggerFrame } from "./Menu";
import { CapsuleControls, classes, pressScale } from "./styles";
import { Tip } from "./Tip";
import { Txt } from "./Txt";

export function ContextToggle(props: {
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
      class={classes("shrink-0 disabled:opacity-40", contextTriggerFrame(capsule), pressScale)}
      classList={{ "hover:bg-surface-2": props.disabled !== true }}
      onChange={(event) => props.onChange(event.pressed)}
    >
      <View class={`size-3.5 items-center justify-center border transition-colors duration-150 ease-out ${corner.glyph}`}
        classList={{ "border-ink bg-ink": props.pressed, "border-fg-4": !props.pressed }}>
        <View class="transition-opacity duration-150 ease-out" classList={{ "opacity-0": !props.pressed }}>
          <Icon name="check" size={12} tone="on-ink" />
        </View>
      </View>
      <Txt size="small" tone="3" lines={1}>{props.label}</Txt>
    </Toggle>
  );
}
