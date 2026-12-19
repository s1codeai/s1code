import { View } from "nsh";
import { Switch as BaseSwitch } from "nsh/base";
import { FailureMark, failureSlot, pressing } from "./failure";
import { isNarrow } from "./layout";
import { focusRing } from "./styles";

export type SwitchProps = {
  checked: boolean;
  compact?: boolean;
  label: string;
  disabled?: boolean;
  testID?: string;
  onChange: (checked: boolean) => void;
};

export function Switch(props: SwitchProps) {
  const failure = failureSlot();
  return (
    <View class="shrink-0 flex-row items-center gap-1.5">
      <FailureMark slot={failure} testID={props.testID ? `${props.testID}-failed` : undefined} />
      <BaseSwitch
        testID={props.testID}
        checked={props.checked}
        disabled={props.disabled}
        accessibilityLabel={props.label}
        classList={{ "cursor-pointer": !props.disabled }}
        hitSlop={isNarrow() ? 12 : 4}
        onChange={(event) => pressing(failure, () => props.onChange(event.checked))}
        class={`shrink-0 rounded-full ${focusRing} disabled:opacity-40`}
        trackClass={props.compact
          ? "h-4 w-[26px] justify-center rounded-full bg-track px-0.5 transition-colors duration-120 ease-out checked:bg-pick-action"
          : "h-5 w-8 justify-center rounded-full bg-track px-0.5 transition-colors duration-120 ease-out checked:bg-ink"}
        thumbClass={props.compact
          ? "size-3 rounded-full bg-on-material shadow-sm transition duration-120 ease-out checked:translate-x-2.5"
          : "size-4 rounded-full bg-knob shadow-sm transition duration-120 ease-out checked:translate-x-3 checked:bg-knob-on"}
      />
    </View>
  );
}
