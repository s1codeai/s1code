import { View } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon } from "./Icon";
import { Txt } from "./Txt";
import { focusRing } from "./styles";

export type StepItem = { label: string; summary?: string | null };

export function Steps(props: {
  label: string;
  steps: StepItem[];
  current: number;
  testID?: string;
  canOpen?: (index: number) => boolean;
  onOpen?: (index: number) => void;
}) {
  return (
    <View testID={props.testID} accessibilityLabel={props.label} class="flex-row gap-1 rounded-xl border border-line-1 bg-surface-1 p-1">
      <Each of={props.steps}>
        {(step, index) => {
          const done = () => index() < props.current;
          const current = () => index() === props.current;
          const openable = () => !current() && (props.canOpen?.(index()) ?? false);
          return (
            <BaseButton
              testID={props.testID ? `${props.testID}-${index()}` : undefined}
              disabled={!openable()}
              selected={current()}
              accessibilityLabel={step().label}
              onPress={() => props.onOpen?.(index())}
              class={`min-w-0 flex-1 flex-row items-center gap-2 rounded-lg border border-transparent px-2.5 py-2 transition-colors duration-100 selected:border-line-1 selected:bg-raised selected:shadow-sm ${focusRing}`}
              classList={{ "cursor-pointer hover:bg-surface-2": openable() }}
            >
              <View
                class="size-5 shrink-0 items-center justify-center rounded-full border"
                classList={{
                  "border-ink bg-ink": done(),
                  "border-line-2 bg-surface-2": current(),
                  "border-line-1 bg-raised": !done() && !current(),
                }}
              >
                <If when={done()} else={<Txt size="small" weight="medium" tone={current() ? "1" : "3"}>{String(index() + 1)}</Txt>}>
                  <Icon name="check" size={14} tone="on-ink" />
                </If>
              </View>
              <Txt weight="medium" tone={current() ? "1" : "3"} lines={1} shrink>
                {done() && step().summary ? `${step().label}: ${step().summary}` : step().label}
              </Txt>
            </BaseButton>
          );
        }}
      </Each>
    </View>
  );
}
