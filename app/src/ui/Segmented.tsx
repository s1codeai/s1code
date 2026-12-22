import { View, type JSX } from "nsh";
import { Button as BaseButton, Tab, Tabs } from "nsh/base";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { rowHitSlop } from "./hitSlop";
import { horizontalMeasurements, isNarrow } from "./layout";
import { moving } from "./motion";
import { Txt } from "./Txt";
import { control, corner } from "./control";
import { focusRing } from "./styles";

export type SegmentedOption<V extends string = string> = { value: V; label: string; icon?: IconName; mark?: (selected: boolean) => JSX.Element; tooltip?: JSX.Element; testID?: string };

export type SegmentedProps<V extends string = string> = {
  value: V;
  label: string;
  options: SegmentedOption<V>[];
  testID?: string;
  disabled?: boolean;
  iconOnly?: boolean;
  fill?: boolean;
  tooltip?: JSX.Element;
  onChange: (value: V) => void;
};

const segmentGap = 2;
const track = `relative shrink-0 flex-row bg-surface-2 p-0.5 ${corner.row}`;
const thumbFace = `bottom-0.5 top-0.5 border border-line-1 bg-raised shadow-sm ${corner.compact}`;
const segment = `group flex-row items-center justify-center gap-1 border border-transparent disabled:opacity-40 ${control[24].height} ${control[24].corner} ${focusRing}`;
const idle = "hover:bg-surface-2";

function segmentSlop(options: SegmentedOption[], value: string) {
  return isNarrow() ? rowHitSlop(
    6,
    value === options[0]?.value ? undefined : segmentGap,
    value === options.at(-1)?.value ? undefined : segmentGap,
  ) : 0;
}

function SegmentLabel(props: { label: string; selected: boolean }) {
  return <Txt size="small" tone={props.selected ? "1" : "3"} hoverTone="1">{props.label}</Txt>;
}

export function Segmented<V extends string>(props: SegmentedProps<V>) {
  const bounds = horizontalMeasurements();
  const thumb = () => bounds.get(props.value);
  return (
    <View testID={props.testID} accessibilityLabel={props.label} tooltip={props.tooltip} class={track} classList={{ "w-full": props.fill === true }} style={{ gap: segmentGap }}>
      <If when={thumb()}>
        {(place) => (
          <View
            class={`absolute ${thumbFace}`}
            classList={{ "opacity-40": props.disabled === true, "transition-transform duration-120 ease-out": moving() }}
            style={{ left: 0, translate: `${place().x}px 0`, width: place().width }}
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
            hitSlop={segmentSlop(props.options, option().value)}
            onLayout={(event) => bounds.measure(option().value, event.bounds)}
            onPress={() => props.onChange(option().value)}
            class={`${segment} ${props.iconOnly ? "w-7" : "px-2.5"}`}
            classList={{ "min-w-0 flex-1": props.fill === true, [idle]: option().value !== props.value, "selected:border-line-1 selected:bg-raised selected:shadow-sm": thumb() === undefined }}
          >
            <If when={option().mark} else={<If when={option().icon}>{(name) => <Icon name={name()} size={14} tone={option().value === props.value ? "1" : "3"} hoverTone="1" />}</If>}>
              {(mark) => mark()(option().value === props.value)}
            </If>
            <If when={!props.iconOnly}><SegmentLabel label={option().label} selected={option().value === props.value} /></If>
          </BaseButton>
        )}
      </Each>
    </View>
  );
}

export function SegmentedTabs<V extends string>(props: Pick<SegmentedProps<V>, "value" | "label" | "options" | "testID" | "onChange">) {
  return (
    <Tabs testID={props.testID} orientation="horizontal" accessibilityLabel={props.label} class={track} style={{ gap: segmentGap }} indicatorClass={thumbFace}>
      <Each of={props.options} key={(option) => option.value}>
        {(option) => (
          <Tab
            testID={option().testID}
            selected={option().value === props.value}
            accessibilityLabel={option().label}
            hitSlop={segmentSlop(props.options, option().value)}
            onPress={() => props.onChange(option().value)}
            class={`${segment} px-2.5`}
            classList={{ [idle]: option().value !== props.value }}
          >
            <SegmentLabel label={option().label} selected={option().value === props.value} />
          </Tab>
        )}
      </Each>
    </Tabs>
  );
}
