import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatElapsed } from "../../i18n/format";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { openSideChat } from "../../shared/panes";
import { mainFeed } from "../../store/feed";
import { currentThread } from "../../store/selection";
import { cancelRun } from "../../store/threads";
import type { BackgroundWorkView, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Notice, NoticeSlot } from "../../ui/Notice";
import { Pressable } from "../../ui/Pressable";
import { showToast } from "../../ui/Toast";
import { Txt } from "../../ui/Txt";
import { addsToLine, backgroundLine, runningOutput, splitWork, userLine, workHeading } from "./background";
import { StepDetail } from "./Steps";
import { ResultContext, ResultSource } from "../../ui/Result";
import { ShellCommand } from "./ToolDetail";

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

function commandOutput(work: BackgroundWorkView) {
  if (!work.itemId) return undefined;
  mainFeed.itemIds();
  return runningOutput(work, mainFeed.item(work.itemId));
}

function workStatus(work: BackgroundWorkView): string {
  if (work.needsUserAction) return t("state.needsYou");
  return work.holds ? t("state.waiting") : t("background.statusRunning");
}

function Section(props: { work: BackgroundWorkView; thread: ThreadView; onOpen: () => void }) {
  return (
    <View class="gap-1.5" testID={`background-task-${props.work.taskId}`}>
      <View class="min-h-6 flex-row items-center gap-2">
        <Txt weight="medium" lines={1} grow>{workHeading(props.work)}</Txt>
        <Txt size="small" tone="3">{workStatus(props.work)}</Txt>
      </View>
      <If when={props.work.command}>
        {(command) => (
          <View class="rounded-(--radius-row) bg-surface-2 px-2.5 py-2">
            <ShellCommand command={command()} />
          </View>
        )}
      </If>
      <If when={commandOutput(props.work)}>{(item) => <StepDetail value={item()} withCommand={false} />}</If>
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
  const split = () => splitWork(work());
  const line = () => backgroundLine(split().rest);
  const forUser = () => userLine(split().user);
  const open = signal(false);
  const results = ResultContext();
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
  const single = () => (split().rest.length === 1 ? split().rest[0] : undefined);
  const clipped = signal(false);
  const seen = signal<string | undefined>(undefined);
  watch(() => {
    const only = single();
    if (!only?.itemId || addsToLine(only)) return undefined;
    return seen() === only.itemId ? only.itemId : commandOutput(only)?.itemId;
  }, (id) => seen.set(id));
  const details = () => {
    const only = single();
    return !only || addsToLine(only) || clipped() || (!!only.itemId && seen() === only.itemId);
  };
  const subagents = () => split().rest.some((item) => item.kind === "subagent");
  const stopAction = (testID: string) => (
    <Action
      label={stopping() ? t("background.stopping") : t("background.stop")}
      testID={testID}
      disabled={stopping()}
      onPress={stop}
    />
  );
  return (
    <>
      <NoticeSlot when={forUser()} identity={thread()?.threadId}>
        {(current) => (
          <Notice
            glyph="focus"
            title={current().title}
            detail={current().detail ?? undefined}
            tip
            label={current().title}
            testID="background-user-action"
            actions={
              <>
                <Action label={t("background.details")} testID="background-user-action-details" onPress={() => open.set(true)} />
                <If when={split().rest.length === 0}>{stopAction("background-user-action-stop")}</If>
              </>
            }
          />
        )}
      </NoticeSlot>
      <NoticeSlot when={line()} identity={thread()?.threadId}>
        {(current) => (
          <Notice
            icon={subagents() ? "background-waiting" : "terminal"}
            title={current().title}
            titleTone="2"
            onTitleClipped={(value) => clipped.set(value)}
            detail={current().detail ?? undefined}
            tip
            label={current().title}
            testID="background-work"
            actions={
              <>
                <If when={single()?.startedAt}>{(since) => <Elapsed since={since()} />}</If>
                <If when={details()}>
                  <Action label={t("background.details")} testID="background-work-details" onPress={() => open.set(true)} />
                </If>
                {stopAction("background-work-stop")}
              </>
            }
          />
        )}
      </NoticeSlot>
      <Dialog
        open={open() && !results?.reading()}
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
              {(item) => (
                <ResultSource.Provider value={() => item().itemId ?? ""}>
                  <Section work={item()} thread={owner()} onOpen={() => open.set(false)} />
                </ResultSource.Provider>
              )}
            </Each>
          )}
        </If>
      </Dialog>
    </>
  );
}
