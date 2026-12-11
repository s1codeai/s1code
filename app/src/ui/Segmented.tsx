import { signal, View, type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { isNarrow } from "./layout";
import { layoutNext } from "./motion";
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

type Bounds = { x: number; width: number };

export function Segmented<V extends string>(props: SegmentedProps<V>) {
  const bounds = signal<Record<string, Bounds>>({});
  const thumb = () => bounds()[props.value];
  return (
    <View testID={props.testID} accessibilityLabel={props.label} tooltip={props.tooltip} class="relative shrink-0 flex-row gap-0.5 rounded-lg bg-surface-2 p-0.5">
      <If when={thumb()}>
        {(place) => (
          <View
            class="absolute bottom-0.5 top-0.5 rounded-md border border-line-1 bg-raised shadow-sm"
            classList={{ "opacity-40": props.disabled === true }}
            style={{ left: place().x, width: place().width }}
          />
        )}
      </If>
      <Each of={props.options} key={(option) => option.value}>
        {(option) => (
          <BaseButton
            testID={option().testID}
            disabled={props.disabled}
            selected={option().value === props.value}
            accessibilityLabel={option().label}
            tooltip={option().tooltip}
            hitSlop={isNarrow() ? 6 : 0}
            onLayout={(event) => bounds.set({ ...bounds(), [option().value]: { x: event.bounds.origin.x, width: event.bounds.size.width } })}
            onPress={() => {
              if (option().value !== props.value) layoutNext("snap");
              props.onChange(option().value);
            }}
            class={`group h-[22px] cursor-pointer flex-row items-center justify-center gap-1 rounded-md border border-transparent ${props.iconOnly ? "w-7" : "px-2.5"} transition-colors duration-100 disabled:opacity-40 ${focusRing}`}
            classList={{ "hover:bg-surface-2 active:bg-surface-3": option().value !== props.value, "selected:border-line-1 selected:bg-raised selected:shadow-sm": thumb() === undefined }}
          >
            <If when={option().icon}>{(name) => <Icon name={name()} size={14} tone={option().value === props.value ? "1" : "3"} hoverTone="1" />}</If>
            <If when={!props.iconOnly}>
              <Txt size="small" tone={option().value === props.value ? "1" : "3"} hoverTone="1">
                {option().label}
              </Txt>
            </If>
          </BaseButton>
        )}
      </Each>
    </View>
  );
}
