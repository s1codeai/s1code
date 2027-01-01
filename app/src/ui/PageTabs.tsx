import { View, type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { control, corner, rowSlot } from "./control";
import { Icon } from "./Icon";
import { horizontalMeasurements } from "./layout";
import { glide } from "./motion";
import type { SegmentedProps } from "./Segmented";
import { floating, focusRing } from "./styles";
import { Txt } from "./Txt";

const faces = {
  capsule: { row: `h-9 shrink-0 items-center gap-[3px] p-[3px] shadow-md ${floating} ${corner.round}`, tab: `h-full px-3.5 ${corner.round}`, mark: `inset-y-[3px] bg-surface-3 ${corner.round}`, shift: -1, trim: 0 },
  bar: { row: "h-full", tab: "h-full px-2.5", mark: "-bottom-px h-0.5 rounded-full bg-ink", shift: 10, trim: 20 },
} as const;

function WordTabs<V extends string>(props: Pick<SegmentedProps<V>, "value" | "label" | "options" | "onChange"> & { face: keyof typeof faces }) {
  const face = faces[props.face];
  const bounds = horizontalMeasurements();
  const place = () => props.options.some((option) => option.value === props.value) ? bounds.get(props.value) : undefined;
  const slide = glide(() => `${place()?.x}/${place()?.width}`, () => place() !== undefined, "smooth");
  return <View role="tablist" accessibilityLabel={props.label} class={`relative min-w-0 flex-row ${face.row}`}>
    <If when={place()}>
      {(at) => <View ref={slide} class={`absolute pointer-events-none ${face.mark}`} style={{ left: at().x + face.shift, width: at().width - face.trim }} />}
    </If>
    <Each of={props.options} key={(option) => option.value}>
      {(option) => {
        const active = () => option().value === props.value;
        return <BaseButton role="tab" testID={option().testID} selected={active()} accessibilityLabel={option().label}
          class={`group relative min-w-0 items-center justify-center ${face.tab} ${focusRing}`}
          classList={{ "transition-colors ease-out": props.face === "capsule", "hover:bg-surface-2 duration-0": props.face === "capsule" && !active(), "duration-180": props.face === "capsule" && active() }}
          onLayout={(event) => bounds.measure(option().value, event.bounds)}
          onPress={() => props.onChange(option().value)}>
          <Txt lines={1} weight="semibold" tone={active() ? "1" : "3"} hoverTone="1">{option().label}</Txt>
        </BaseButton>;
      }}
    </Each>
  </View>;
}

export function PageTabs<V extends string>(props: Pick<SegmentedProps<V>, "value" | "label" | "options" | "onChange"> & {
  variant?: "pill" | "bar" | "capsule"; trailing?: Partial<Record<V, JSX.Element>>;
}) {
  if (props.variant === "bar" || props.variant === "capsule") return <WordTabs {...props} face={props.variant} />;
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
          <If when={active() && props.variant !== "pill"}><View class="absolute -bottom-0.5 inset-x-2 h-0.5 rounded-full bg-ink" /></If>
        </BaseButton>;
      }}
    </Each>
  </View>;
}
