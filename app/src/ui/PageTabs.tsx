import { View, type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { control, rowSlot } from "./control";
import { Icon } from "./Icon";
import type { SegmentedProps } from "./Segmented";
import { focusRing } from "./styles";
import { Txt } from "./Txt";

export function PageTabs<V extends string>(props: Pick<SegmentedProps<V>, "value" | "label" | "options" | "onChange"> & {
  variant?: "pill"; trailing?: Partial<Record<V, JSX.Element>>;
}) {
  const height = rowSlot().height();
  return <View role="tablist" accessibilityLabel={props.label} class="min-w-0 flex-row gap-0.5" classList={{ "shrink-0": props.variant === "pill" }}>
    <Each of={props.options} key={(option) => option.value}>
      {(option) => {
        const active = () => option().value === props.value;
        return <BaseButton role="tab" testID={option().testID} selected={active()} accessibilityLabel={option().label}
          class={`relative min-w-0 flex-row items-center gap-1 ${control[height].height} ${control[height].corner} ${focusRing}`}
          classList={{
            "px-2": props.variant !== "pill" || height === 24,
            "px-2.5": props.variant === "pill" && height === 28,
            "selected:bg-surface-3": props.variant === "pill",
            "hover:bg-surface-2": !active(),
          }}
          onPress={() => props.onChange(option().value)}>
          <If when={option().icon}>{(icon) => <Icon name={icon()} size={14} tone={active() ? "1" : "2"} />}</If>
          <Txt size="small" lines={1} shrink tone={active() ? "1" : "2"} weight={active() ? "medium" : "normal"}>{option().label}</Txt>
          {props.trailing?.[option().value]}
          <If when={active() && props.variant !== "pill"}><View class="absolute -bottom-0.5 left-2 h-0.5 w-4 rounded-full bg-ink" /></If>
        </BaseButton>;
      }}
    </Each>
  </View>;
}
