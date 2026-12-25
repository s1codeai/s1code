import { View } from "nsh";
import { Glyph } from "../../../ui/Glyph";
import { Icon } from "../../../ui/Icon";
import { Txt } from "../../../ui/Txt";

export type Step = { label: string; detail?: string };

export function Steps(props: { steps: Step[]; current: number; waiting?: boolean }) {
  const glyph = (index: number) => {
    if (index !== props.current) return "ring";
    return props.waiting ? "warning" : "spin";
  };
  return (
    <View class="gap-1" testID="add-machine-steps">
      <Each of={props.steps}>
        {(step, index) => (
          <View class="h-7 flex-row items-center gap-2.5" testID={`add-machine-step-${index()}`}
            accessibilityState={{ busy: index() === props.current }}>
            <View class="w-4 items-center">
              <If when={index() < props.current} else={<Glyph kind={glyph(index())} />}>
                <Icon name="check" size={14} tone="success" />
              </If>
            </View>
            <Txt tone={index() > props.current ? "4" : "1"} lines={1}>{step().label}</Txt>
            <View class="min-w-0 flex-1 items-end">
              <If when={index() === props.current ? step().detail : undefined}>
                {(detail) => <Txt size="small" tone="3" lines={1}>{detail()}</Txt>}
              </If>
            </View>
          </View>
        )}
      </Each>
    </View>
  );
}

export function Numbered(props: { items: string[] }) {
  return (
    <View class="gap-2.5">
      <Each of={props.items}>
        {(text, index) => (
          <View class="flex-row items-start gap-2">
            <View class="size-5 items-center justify-center rounded-full bg-surface-2"><Txt size="kbd" tone="2" tabular>{String(index() + 1)}</Txt></View>
            <View class="min-h-5 min-w-0 flex-1 justify-center"><Txt tone="2">{text()}</Txt></View>
          </View>
        )}
      </Each>
    </View>
  );
}
