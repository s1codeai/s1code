import { signal, View } from "nsh";
import { pending } from "../lib/timers";
import { Button as BaseButton, Toast as BaseToast, ToastManager, ToastStack, type ToastEntry } from "nsh/base";
import { focusRing } from "./styles";
import { Txt } from "./Txt";

const manager = new ToastManager();
const entries = signal<ToastEntry[]>([]);
const ticker = pending();
let counter = 0;
let paused = false;
export type ToastAction = { label: () => string; onPress: () => void };
const texts = new Map<string, { title: () => string; detail?: () => string; action?: ToastAction }>();

function refresh() {
  entries.set(manager.visible(3));
}

function tick() {
  const step = manager.advance(paused);
  for (const removed of step.removed) texts.delete(removed.id);
  if (step.changed) refresh();
  if (manager.isEmpty()) ticker.cancel();
}

export function showToast(title: () => string, detail?: () => string, action?: ToastAction) {
  counter += 1;
  const id = `toast-${counter}`;
  texts.set(id, { title, detail, action });
  manager.push(id, id, { timeout: action ? 8000 : 2600 });
  refresh();
  if (!ticker.waiting()) ticker.every(100, tick);
}

export function ToastHost() {
  return (
    <If when={entries().length > 0}>
      <View class="absolute inset-x-4 bottom-[22px] items-center" style={{ pointerEvents: "box-none" }}>
        <ToastStack
          class="w-full items-center"
          style={{ pointerEvents: "box-none" }}
          placement="bottomCenter"
          onExpandedChange={(event) => (paused = event.expanded)}
          onCancel={() => {
            const newest = entries().at(-1);
            if (newest) manager.dismiss(newest.id);
            refresh();
          }}
        >
          <Each of={entries()} key={(entry) => entry.id}>
            {(entry) => (
              <BaseToast
                testID="toast"
                transitionStatus={entry().status}
                swipeDirection="down"
                onDismissRequest={() => {
                  manager.dismiss(entry().id);
                  refresh();
                }}
                startingClass="opacity-0 translate-y-1.5"
                endingClass="opacity-0"
                class="max-w-[560px] flex-row items-center gap-3 self-center bg-ink py-1.5 pl-[13px] shadow-lg transition-all duration-150"
                classList={{
                  "rounded-full": !texts.get(entry().id)?.detail,
                  "rounded-xl": Boolean(texts.get(entry().id)?.detail),
                  "pr-[13px]": !texts.get(entry().id)?.action,
                  "pr-2": Boolean(texts.get(entry().id)?.action),
                }}
              >
                <View class="min-w-0 shrink">
                  <Txt tone="on-ink" lines={1}>
                    {texts.get(entry().id)?.title() ?? ""}
                  </Txt>
                  <If when={texts.get(entry().id)?.detail?.()}>
                    {(detail) => <Txt size="small" tone="on-ink" lines={2}>{detail()}</Txt>}
                  </If>
                </View>
                <If when={texts.get(entry().id)?.action}>
                  {(action) => (
                    <BaseButton
                      testID="toast-action"
                      accessibilityLabel={action().label()}
                      onPress={() => {
                        action().onPress();
                        manager.dismiss(entry().id);
                        refresh();
                      }}
                      class={`h-6 shrink-0 cursor-pointer items-center justify-center rounded-full bg-on-ink/15 px-2.5 hover:bg-on-ink/25 ${focusRing}`}
                    >
                      <Txt size="small" weight="medium" tone="on-ink">{action().label()}</Txt>
                    </BaseButton>
                  )}
                </If>
              </BaseToast>
            )}
          </Each>
        </ToastStack>
      </View>
    </If>
  );
}
