import { cleanup, Overlay, signal, untracked, View } from "nsh";
import { Button as BaseButton, Toast as BaseToast, ToastManager, ToastStack, type ToastEntry } from "nsh/base";
import { pending } from "../lib/timers";
import { windowFocused } from "../lib/windowFocus";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { hoverWidth } from "./layout";
import { focusRing } from "./styles";
import { Txt } from "./Txt";

export type ToastTone = "info" | "success" | "error";
export type ToastAction = { label: () => string; onPress: () => void };
export type ToastOptions = {
  tone?: ToastTone;
  detail?: () => string;
  action?: ToastAction;
  key?: string;
  onGone?: () => void;
};

type ToastContent = { title: () => string; detail?: () => string; action?: ToastAction; tone: ToastTone; onGone?: () => void };

const toneTimeouts: Record<ToastTone, number> = { info: 3000, success: 3000, error: 6000 };
const toneIcons: Record<ToastTone, IconName | null> = { info: null, success: "check-circle", error: "alert-circle" };
const toneRoles: Record<ToastTone, "status" | "alert"> = { info: "status", success: "status", error: "alert" };
const ACTION_TIMEOUT = 8000;
const VISIBLE_LIMIT = 3;

const motion = { duration: 140, exitDuration: 100 };
const manager = new ToastManager(motion);
const entries = signal<ToastEntry[]>([]);
const ticker = pending();
const contents = new Map<string, ToastContent>();
let expanded = false;
const layers = signal<readonly symbol[]>([]);

function refresh() {
  entries.set(manager.visible(VISIBLE_LIMIT));
}

function tick() {
  const step = manager.advance(expanded || !untracked(windowFocused));
  for (const { id } of step.removed) {
    contents.get(id)?.onGone?.();
    contents.delete(id);
  }
  if (step.changed) refresh();
  if (manager.isEmpty()) ticker.cancel();
}

export function dismissToast(id: string) {
  manager.dismiss(id);
  refresh();
}

export function showToast(title: () => string, options: ToastOptions = {}) {
  const tone = options.tone ?? "info";
  const id = options.key ?? `${tone}:${title()}\n${options.detail?.() ?? ""}`;
  contents.get(id)?.onGone?.();
  contents.set(id, { title, detail: options.detail, action: options.action, tone, onGone: options.onGone });
  const timeout = options.action ? Math.max(ACTION_TIMEOUT, toneTimeouts[tone]) : toneTimeouts[tone];
  manager.push(id, id, { timeout });
  refresh();
  if (!ticker.waiting()) ticker.every(100, tick);
}

export function ToastHost(props: { clearFooter?: boolean }) {
  return (
    <If when={layers().length === 0 && entries().length > 0}>
      <View class="absolute inset-x-4 items-center" style={{ pointerEvents: "box-none", bottom: props.clearFooter ? 56 : 22 }}>
        <Toasts closeOnEscape />
      </View>
    </If>
  );
}

export function DialogToasts() {
  const layer = Symbol("toast-layer");
  layers.update((current) => [...current, layer]);
  cleanup(() => layers.update((current) => current.filter((entry) => entry !== layer)));
  return (
    <If when={layers().at(-1) === layer && entries().length > 0}>
      <Overlay class="inset-x-4 bottom-[22px] items-center" style={{ pointerEvents: "box-none" }}>
        <Toasts closeOnEscape={false} />
      </Overlay>
    </If>
  );
}

function Toasts(props: { closeOnEscape: boolean }) {
  cleanup(() => (expanded = false));
  return (
    <ToastStack
      motion={motion}
      class="w-full items-center"
      style={{ pointerEvents: "box-none" }}
      placement="bottomCenter"
      closeOnEscape={props.closeOnEscape}
      onExpandedChange={(event) => (expanded = event.expanded)}
      onCancel={() => {
        const newest = entries().filter((entry) => entry.status !== "ending").at(-1);
        if (newest) dismissToast(newest.id);
      }}
    >
      <Each of={entries()} key={(entry) => entry.id}>
        {(entry) => {
          const content = () => contents.get(entry().id);
          return (
            <BaseToast
              testID="toast"
              role={toneRoles[content()?.tone ?? "info"]}
              transitionStatus={entry().status}
              swipeDirection="down"
              onDismissRequest={() => dismissToast(entry().id)}
              startingClass="opacity-0 translate-y-1.5"
              endingClass="opacity-0"
              style={{ maxWidth: hoverWidth(560) }}
              class={`flex-row items-center gap-2 self-center bg-ink py-1.5 pl-[13px] shadow-lg transition duration-100 ease-out`}
              classList={{
                "rounded-full": !content()?.detail,
                "rounded-(--radius-card)": Boolean(content()?.detail),
                "pr-[13px]": !content()?.action,
                "pr-2": Boolean(content()?.action),
              }}
            >
              <If when={toneIcons[content()?.tone ?? "info"]}>
                {(icon) => <Icon testID={`toast-icon-${content()?.tone}`} name={icon()} tone="on-ink" />}
              </If>
              <View class="min-w-0 shrink">
                <Txt tone="on-ink" lines={1} testID="toast-title">
                  {content()?.title() ?? ""}
                </Txt>
                <If when={content()?.detail?.()}>
                  {(detail) => <Txt size="small" tone="on-ink" lines={3}>{detail()}</Txt>}
                </If>
              </View>
              <If when={content()?.action}>
                {(action) => (
                  <BaseButton
                    testID="toast-action"
                    accessibilityLabel={action().label()}
                    onPress={() => {
                      action().onPress();
                      dismissToast(entry().id);
                    }}
                    class={`ml-1 h-6 shrink-0 cursor-pointer items-center justify-center rounded-full bg-on-ink/15 px-2.5 hover:bg-on-ink/25 ${focusRing}`}
                  >
                    <Txt size="small" weight="medium" tone="on-ink">{action().label()}</Txt>
                  </BaseButton>
                )}
              </If>
            </BaseToast>
          );
        }}
      </Each>
    </ToastStack>
  );
}
