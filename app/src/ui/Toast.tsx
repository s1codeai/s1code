import { signal, View } from "nsh";
import { pending } from "../lib/timers";
import { Toast as BaseToast, ToastManager, ToastStack, type ToastEntry } from "nsh/base";
import { Txt } from "./Txt";

const manager = new ToastManager();
const entries = signal<ToastEntry[]>([]);
const ticker = pending();
let counter = 0;
let paused = false;
const texts = new Map<string, { title: () => string; detail?: () => string }>();

function refresh() {
  entries.set(manager.visible(3));
}

function tick() {
  const step = manager.advance(paused);
  for (const removed of step.removed) texts.delete(removed.id);
  if (step.changed) refresh();
  if (manager.isEmpty()) ticker.cancel();
}

export function showToast(title: () => string, detail?: () => string) {
  counter += 1;
  const id = `toast-${counter}`;
  texts.set(id, { title, detail });
  manager.push(id, id, { timeout: 2600 });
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
                class="max-w-[560px] self-center bg-ink px-[13px] py-1.5 shadow-lg transition-all duration-150"
                classList={{ "rounded-full": !texts.get(entry().id)?.detail, "rounded-xl": Boolean(texts.get(entry().id)?.detail) }}
              >
                <Txt tone="on-ink" lines={1}>
                  {texts.get(entry().id)?.title() ?? ""}
                </Txt>
                <If when={texts.get(entry().id)?.detail?.()}>
                  {(detail) => <Txt size="small" tone="on-ink" lines={2}>{detail()}</Txt>}
                </If>
              </BaseToast>
            )}
          </Each>
        </ToastStack>
      </View>
    </If>
  );
}
