import { View } from "nsh";
import { Radio, RadioGroup } from "nsh/base";
import { isNarrow } from "./layout";
import { focusRing, settingCell } from "./styles";
import { Txt } from "./Txt";

export type RadioOption<V extends string = string> = { value: V; label: string; description?: string; disabled?: boolean };

export function RadioRows<V extends string>(props: {
  label: string;
  value: V;
  options: RadioOption<V>[];
  disabled?: boolean;
  testID: string;
  onChange: (value: V) => void;
}) {
  return (
    <RadioGroup axis="vertical" accessibilityLabel={props.label} testID={props.testID}>
      <Each of={props.options} key={(option) => option.value}>
        {(option) => (
          <Radio
            testID={`${props.testID}-${option().value}`}
            accessibilityLabel={option().label}
            checked={option().value === props.value}
            disabled={props.disabled || option().disabled}
            onChange={() => props.onChange(option().value)}
            class={`group w-full hover:bg-surface-2 disabled:opacity-40 ${focusRing}`}
          >
            <View class={`min-h-11 flex-row items-center gap-3 py-2 ${settingCell}`}>
              <View class="size-4 shrink-0 items-center justify-center rounded-full border border-line-2 bg-raised group-checked:border-ink group-checked:bg-ink">
                <If when={option().value === props.value}><View class="size-1.5 rounded-full bg-on-ink" /></If>
              </View>
              <View class="min-w-0 flex-1 gap-0.5">
                <Txt lines={1}>{option().label}</Txt>
                <If when={option().description}>{(text) => <Txt size="small" tone="3" lines={isNarrow() ? undefined : 1}>{text()}</Txt>}</If>
              </View>
            </View>
          </Radio>
        )}
      </Each>
    </RadioGroup>
  );
}
