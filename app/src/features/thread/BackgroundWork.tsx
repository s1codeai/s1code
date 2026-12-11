import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatElapsed } from "../../i18n/format";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { activeSideChat, openSideChat } from "../../shared/panes";
import { currentThread } from "../../store/selection";
import { cancelRun } from "../../store/threads";
import type { BackgroundWorkView, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { composerOverhang } from "../../ui/layout";
import { Pressable } from "../../ui/Pressable";
import { showToast } from "../../ui/Toast";
import { Txt } from "../../ui/Txt";
import { backgroundLine, workHeading } from "./background";

const STOP_RETRY_MS = 10_000;
const TICK_MS = 1_000;

function Action(props: { label: string; testID: string; disabled?: boolean; onPress: () => void }) {
  return (
    <Pressable shape="chip" label={props.label} testID={props.testID} disabled={props.disabled} onPress={props.onPress}>
      <Txt size="small" tone={props.disabled ? "4" : "1"} hoverTone="1">{props.label}</Txt>
    </Pressable>
  );
}

function Elapsed(props: { since: number }) {
  const now = signal(Date.now());
  const ticker = pending();
  ticker.every(TICK_MS, () => now.set(Date.now()));
  return <Txt size="small" tone="3" tabular testID="background-elapsed">{formatElapsed(now() - props.since)}</Txt>;
}

function Section(props: { work: BackgroundWorkView; thread: ThreadView; onOpen: () => void }) {
  return (
    <View class="gap-1.5" testID={`background-task-${props.work.taskId}`}>
      <View class="min-h-6 flex-row items-center gap-2">
        <Txt weight="medium" lines={1} grow>{workHeading(props.work)}</Txt>
        <Txt size="small" tone="3">{props.work.holds ? t("state.waiting") : t("background.statusRunning")}</Txt>
      </View>
      <If when={props.work.command}>
        {(command) => (
          <View class="rounded-(--radius-row) bg-surface-2 px-2.5 py-2">
            <Txt size="code" tone="2">{command()}</Txt>
          </View>
        )}
      </If>
      <If when={props.work.progress}>{(progress) => <Txt size="small" tone="3">{progress()}</Txt>}</If>
      <If when={props.work.childThreadId}>
        {(child) => (
          <View class="flex-row">
            <Button
              label={t("background.openSubagent")}
              variant="outline"
              testID={`background-open-${props.work.taskId}`}
              onPress={() => {
                props.onOpen();
                openSideChat(child(), props.thread.envId, props.thread.threadId);
              }}
            />
          </View>
        )}
      </If>
    </View>
  );
}

export function BackgroundWorkLine() {
  const thread = () => currentThread();
  const work = () => thread()?.background ?? [];
  const line = () => backgroundLine(work());
  const open = signal(false);
  const stopping = signal(false);
  const retry = pending();
  watch(() => work().length === 0, (empty) => {
    if (!empty) return;
    stopping.set(false);
    open.set(false);
    retry.cancel();
  });
  watch(() => thread()?.threadId, () => {
    stopping.set(false);
    retry.cancel();
  });
  const stop = () => {
    const current = thread();
    if (!current || stopping()) return;
    stopping.set(true);
    retry.after(STOP_RETRY_MS, () => stopping.set(false));
    cancelRun(current.envId, current.threadId)
      .then((result) => {
        if (result.ok) return;
        stopping.set(false);
        showToast(() => t("background.stopFailed"), { tone: "error" });
      })
      .catch(() => {
        stopping.set(false);
        showToast(() => t("background.stopFailed"), { tone: "error" });
      });
  };
  const single = () => (work().length === 1 ? work()[0] : undefined);
  const subagents = () => work().some((item) => item.kind === "subagent");
  const hidden = () => {
    const side = activeSideChat()?.threadId;
    return side !== undefined && work().every((item) => item.childThreadId === side);
  };
  return (
    <If when={hidden() ? null : line()}>
      {(current) => (
        <View class="w-full pb-2" style={{ paddingHorizontal: composerOverhang }}>
          <View class="h-8 w-full flex-row items-center gap-2 pl-3 pr-1" testID="background-work" accessibilityLabel={current().title}>
            <Icon name={subagents() ? "background-waiting" : "terminal"} size={14} tone="3" />
            <Txt size="small" tone="2" lines={1} shrink testID="background-work-title">{current().title}</Txt>
            <Txt size="small" tone="4" lines={1} grow testID="background-work-detail">{current().detail ?? ""}</Txt>
            <If when={single()?.startedAt}>{(since) => <Elapsed since={since()} />}</If>
            <Action label={t("background.details")} testID="background-work-details" onPress={() => open.set(true)} />
            <Action
              label={stopping() ? t("background.stopping") : t("background.stop")}
              testID="background-work-stop"
              disabled={stopping()}
              onPress={stop}
            />
          </View>
          <Dialog
            open={open()}
            title={t("background.dialogTitle")}
            dismissLabel={t("common.close")}
            testID="background-work-dialog"
            onOpenChange={(next) => open.set(next)}
            actions={
              <Button
                label={stopping() ? t("background.stopping") : t("background.stop")}
                disabled={stopping()}
                testID="background-work-dialog-stop"
                onPress={stop}
              />
            }
          >
            <If when={thread()}>
              {(owner) => (
                <Each of={work()} key={(item) => item.taskId}>
                  {(item) => <Section work={item()} thread={owner()} onOpen={() => open.set(false)} />}
                </Each>
              )}
            </If>
          </Dialog>
        </View>
      )}
    </If>
  );
}
