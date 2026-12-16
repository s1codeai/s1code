import { Switch as BaseSwitch } from "nsh/base";
import { isNarrow } from "./layout";
import { focusRing } from "./styles";

export type SwitchProps = {
  checked: boolean;
  label: string;
  disabled?: boolean;
  testID?: string;
  onChange: (checked: boolean) => void;
};

export function Switch(props: SwitchProps) {
  return (
    <BaseSwitch
      testID={props.testID}
      checked={props.checked}
      disabled={props.disabled}
      accessibilityLabel={props.label}
      classList={{ "cursor-pointer": !props.disabled }}
      hitSlop={isNarrow() ? 12 : 4}
      onChange={(event) => props.onChange(event.checked)}
      class={`shrink-0 rounded-full ${focusRing} disabled:opacity-40`}
      trackClass="h-5 w-8 justify-center rounded-full bg-track px-0.5 transition-colors duration-120 ease-out checked:bg-ink"
      thumbClass="size-4 rounded-full bg-knob shadow-sm transition duration-120 ease-out checked:translate-x-3 checked:bg-knob-on"
    />
  );
}
