import { Switch as BaseSwitch } from "nsh/base";
import { isNarrow } from "./layout";
import { focusRing } from "./styles";
import { ease } from "./motion";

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
      hitSlop={isNarrow() ? 12 : 4}
      onChange={(event) => props.onChange(event.checked)}
      class={`shrink-0 rounded-full ${focusRing} disabled:opacity-40`}
      trackClass="h-5 w-8 justify-center rounded-full bg-track px-0.5 transition-colors duration-150 checked:bg-ink"
      thumbClass={`size-4 rounded-full bg-knob shadow-sm transition ${ease.pop} checked:translate-x-3 checked:bg-knob-on`}
    />
  );
}
