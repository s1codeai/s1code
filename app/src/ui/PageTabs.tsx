import { View } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon } from "./Icon";
import type { SegmentedProps } from "./Segmented";
import { focusRing } from "./styles";
import { Txt } from "./Txt";

export function PageTabs<V extends string>(props: Pick<SegmentedProps<V>, "value" | "label" | "options" | "onChange">) {
  return <View role="tablist" accessibilityLabel={props.label} class="min-w-0 flex-row gap-0.5">
    <Each of={props.options} key={(option) => option.value}>
      {(option) => {
        const active = () => option().value === props.value;
        return <BaseButton role="tab" testID={option().testID} selected={active()} accessibilityLabel={option().label}
          class={`relative cursor-pointer h-8 min-w-0 flex-row items-center gap-1 rounded-(--radius-row) px-1.5 hover:bg-surface-2 ${focusRing}`}
          onPress={() => props.onChange(option().value)}>
          <If when={option().icon}>{(icon) => <Icon name={icon()} size={14} tone={active() ? "1" : "2"} />}</If>
          <Txt size="small" lines={1} shrink tone={active() ? "1" : "2"} weight={active() ? "medium" : "normal"}>{option().label}</Txt>
          <If when={active()}><View class="absolute bottom-0 left-1.5 h-[2px] w-4 rounded-full bg-ink" /></If>
        </BaseButton>;
      }}
    </Each>
  </View>;
}
