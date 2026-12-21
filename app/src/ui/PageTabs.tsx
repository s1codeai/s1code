import { View } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon } from "./Icon";
import type { SegmentedProps } from "./Segmented";
import { focusRing } from "./styles";
import { Txt } from "./Txt";

export function PageTabs<V extends string>(props: Pick<SegmentedProps<V>, "value" | "label" | "options" | "onChange"> & {
  variant?: "text"; counts?: Partial<Record<V, number | undefined>>;
}) {
  return <View role="tablist" accessibilityLabel={props.label} class="min-w-0 flex-row" classList={{ "gap-0.5": props.variant !== "text", "gap-4": props.variant === "text" }}>
    <Each of={props.options} key={(option) => option.value}>
      {(option) => {
        const active = () => option().value === props.value;
        return <BaseButton role="tab" testID={option().testID} selected={active()} accessibilityLabel={option().label}
          class={`relative min-w-0 flex-row items-center gap-1 ${focusRing}`}
          classList={{
            "h-8 rounded-(--radius-row) px-1.5 hover:bg-surface-2": props.variant !== "text",
            "h-9": props.variant === "text",
          }}
          onPress={() => props.onChange(option().value)}>
          <If when={option().icon}>{(icon) => <Icon name={icon()} size={14} tone={active() ? "1" : "2"} />}</If>
          <Txt size="small" lines={1} shrink tone={active() ? "1" : "2"} weight={active() ? "medium" : "normal"}>{option().label}</Txt>
          <If when={props.counts?.[option().value]}>{(count) => <Txt size="kbd" tone="3" tabular>{count()}</Txt>}</If>
          <If when={active()}><View class="absolute bottom-0 h-[2px] rounded-full bg-ink"
            classList={{ "left-1.5 w-4": props.variant !== "text", "inset-x-0": props.variant === "text" }} /></If>
        </BaseButton>;
      }}
    </Each>
  </View>;
}
