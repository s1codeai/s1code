import { View, type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { isNarrow } from "./layout";
import { Txt } from "./Txt";
import { focusRing } from "./styles";

export type SegmentedOption<V extends string = string> = { value: V; label: string; icon?: IconName; tooltip?: JSX.Element; testID?: string };

export type SegmentedProps<V extends string = string> = {
  value: V;
  label: string;
  options: SegmentedOption<V>[];
  testID?: string;
  disabled?: boolean;
  iconOnly?: boolean;
  tooltip?: JSX.Element;
  onChange: (value: V) => void;
};

export function Segmented<V extends string>(props: SegmentedProps<V>) {
  return (
    <View testID={props.testID} accessibilityLabel={props.label} tooltip={props.tooltip} class="shrink-0 flex-row gap-0.5 rounded-lg bg-surface-2 p-0.5">
      <Each of={props.options} key={(option) => option.value}>
        {(option) => (
          <BaseButton
            testID={option().testID}
            disabled={props.disabled}
            selected={option().value === props.value}
            accessibilityLabel={option().label}
            tooltip={option().tooltip}
            hitSlop={isNarrow() ? 6 : 0}
            onPress={() => props.onChange(option().value)}
            class={`group h-[22px] cursor-pointer flex-row items-center justify-center gap-1 rounded-md border border-transparent ${props.iconOnly ? "w-7" : "px-2.5"} transition-colors duration-100 selected:border-line-1 selected:bg-raised selected:shadow-sm disabled:opacity-40 ${focusRing}`}
            classList={{ "hover:bg-surface-2 active:bg-surface-3": option().value !== props.value }}
          >
            <If when={option().icon}>{(name) => <Icon name={name()} size={14} tone={option().value === props.value ? "1" : "3"} hoverTone="1" />}</If>
            <If when={!props.iconOnly}>
              <Txt size="small" tone="3" hoverTone="1">
                {option().label}
              </Txt>
            </If>
          </BaseButton>
        )}
      </Each>
    </View>
  );
}
