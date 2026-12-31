import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { moment, task, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { reportAsync } from "../../shared/feedback";
import { agentName } from "../../shared/names";
import { openSideChat } from "../../shared/panes";
import { mainFeed } from "../../store/feed";
import { currentThread } from "../../store/selection";
import { allThreads, descendantsOf, isOnline, stopsAlone, threadOf } from "../../store/session";
import { cancelRun } from "../../store/threads";
import type { BackgroundWorkView, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { ControlRow } from "../../ui/ControlRow";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Elapsed } from "../../ui/Elapsed";
import { isNarrow } from "../../ui/layout";
import { Spinner } from "../../ui/motion";
import { DONE_MS, type ChipState, type NoticeChip } from "../../ui/NoticeChips";
import { Pressable } from "../../ui/Pressable";
import { ResultContext, ResultSource } from "../../ui/Result";
import { callout, menuInset } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { isSideChat } from "../workbench/actions";
import { backgroundEntries, entriesLabel, runningOutput, splitWork, workHeading, workName, type BackgroundEntry } from "./background";
import { StepDetail } from "./Steps";
import { ShellCommand } from "./ToolDetail";

const STOP_RETRY_MS = 10_000;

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
          <View class={callout}>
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

export const backgroundDetails = signal(false);

function EntryRow(props: { entry: BackgroundEntry; agent: string; live: boolean; envId: string; onPress: () => void }) {
  const stop = task((child: ThreadView) => reportAsync(cancelRun(child.envId, child.threadId)));
  const stoppable = () => {
    const child = props.live && props.entry.childThreadId ? threadOf(props.entry.childThreadId, props.envId) : undefined;
    return child?.busy && stopsAlone(child) ? child : undefined;
  };
  return (
    <View class="group relative w-full">
      <Pressable shape="row" label={props.entry.name} testID={`background-row-${props.entry.id}`} onPress={props.onPress}>
        <View class="min-h-7 w-full flex-row items-center gap-2 px-2 py-1" classList={{ "pr-9": stoppable() !== undefined && isNarrow() }}>
          <If when={props.live} else={<Icon name="background-waiting" size={16} tone="3" />}><Spinner size={16} /></If>
          <View class="min-w-0 flex-1">
            <Txt tone="2" hoverTone="1" lines={1}>{props.entry.name}</Txt>
            <If when={props.entry.detail}>{(detail) => <Txt size="small" tone="3" lines={1}>{detail()}</Txt>}</If>
          </View>
          <View classList={{ "group-hover:opacity-0 group-focus-within:opacity-0": stoppable() !== undefined && !isNarrow() }}>
            <If when={props.entry.asking} else={<If when={props.live ? props.entry.since : undefined}>{(since) => <Elapsed since={since()} testID="background-elapsed" />}</If>}>
              <Txt size="small" tone="3">{t("background.asking", { agent: props.agent })}</Txt>
            </If>
          </View>
        </View>
      </Pressable>
      <If when={stoppable()}>
        {(child) => (
          <ControlRow height={24} place="overlay" class={isNarrow() || stop.busy() ? "" : "opacity-0 focus-within:opacity-100 group-hover:opacity-100"}>
            <IconButton icon="stop" label={t("background.stopSubagent")} tip={{ placement: "top" }} busy={stop.busy()} disabled={stop.busy()}
              testID={`background-stop-${props.entry.id}`} onPress={() => void stop(child())} />
          </ControlRow>
        )}
      </If>
    </View>
  );
}

export function createBackgroundWork(askedFor: () => string | undefined, listsChats: () => boolean) {
  const thread = () => currentThread();
  const live = () => isOnline(thread()?.envId ?? "");
  const work = () => thread()?.background ?? [];
  const asking = computed(() => {
    const parent = thread();
    if (!parent?.busy) return [];
    return descendantsOf(parent, allThreads())
      .filter((child) => child.pendingRequest === "question" && !child.archived && !isSideChat(child))
      .map((child) => ({ threadId: child.threadId, title: child.title || t("chip.subagent") }));
  });
  const shown = (entry: BackgroundEntry) => !entry.childThreadId || (listsChats() && entry.childThreadId !== askedFor());
  const entries = computed(() => backgroundEntries(splitWork(work()).rest, asking()).filter(shown));
  const only = () => entries().length === 1 ? entries()[0] : undefined;
  const agent = () => agentName(thread()?.agentId ?? "", thread()?.envId ?? "");
  const listed = signal(false);
  const results = ResultContext();
  const stopping = signal(false);
  const refused = signal(false);
  const stopped = moment<true>(DONE_MS);
  const retry = pending();
  const settle = () => {
    stopping.set(false);
    retry.cancel();
  };
  watch(() => work().length === 0, (empty) => {
    if (!empty) return;
    if (stopping()) stopped.show(true);
    settle();
    refused.set(false);
    backgroundDetails.set(false);
  });
  watch(() => entries().length === 0, (empty) => { if (empty) listed.set(false); });
  const threadId = computed(() => thread()?.threadId);
  watch(threadId, () => {
    settle();
    refused.set(false);
    stopped.clear();
    listed.set(false);
    backgroundDetails.set(false);
  });
  const fail = () => {
    settle();
    refused.set(true);
  };
  const stop = () => {
    const current = thread();
    if (!current || stopping()) return;
    refused.set(false);
    stopping.set(true);
    retry.after(STOP_RETRY_MS, fail);
    cancelRun(current.envId, current.threadId).then((result) => { if (!result.ok) fail(); }).catch(fail);
  };
  const stopButton = (testID: string) => (
    <Button
      size="small"
      label={work().length > 1 ? t("background.stopAll") : t("background.stop")} labels={[t("background.stopAll"), t("background.stop")]}
      failed={refused() ? t("background.stopFailed") : undefined}
      busy={stopping()}
      disabled={stopping() || !live()}
      testID={testID}
      onPress={stop}
    />
  );
  const label = () => {
    if (stopped.value()) return t("background.stopped");
    return stopping() ? t("background.stopping") : entriesLabel(entries());
  };
  const open = (entry: BackgroundEntry) => {
    const owner = thread();
    listed.set(false);
    if (owner && entry.childThreadId) openSideChat(entry.childThreadId, owner.envId, owner.threadId);
    else backgroundDetails.set(true);
  };
  const list = () => (
    <View testID="background-work-list">
      <View class={`gap-px ${menuInset}`}>
        <Each of={entries()} key={(entry) => entry.id}>
          {(entry) => <EntryRow entry={entry()} agent={agent()} live={live()} envId={thread()?.envId ?? ""} onPress={() => open(entry())} />}
        </Each>
      </View>
      <If when={work().length > 0}>
        <View class={`flex-row items-center justify-end border-t border-line-1 ${menuInset}`}>{stopButton("background-work-stop")}</View>
      </If>
    </View>
  );
  const state = (): ChipState => {
    if (stopped.value()) return "done";
    return live() ? "busy" : "action";
  };
  const chip = (): NoticeChip | undefined => {
    const done = stopped.value() === true;
    if (!done && entries().length === 0) return undefined;
    const entry = !done && !stopping() && live() ? only() : undefined;
    return {
      id: "background",
      state: state(),
      icon: "background-waiting",
      label: label(),
      short: !done && !stopping() && entries().length > 1 ? String(entries().length) : undefined,
      note: entry?.asking ? t("background.asking", { agent: agent() }) : undefined,
      since: entry?.asking || isNarrow() ? undefined : entry?.since,
      testID: "background-work",
      panel: {
        label: t("background.dialogTitle"),
        open: listed(),
        onOpenChange: (next) => listed.set(next && entries().length > 0),
        content: list,
      },
    };
  };
  const details = () => (
    <Dialog
      open={backgroundDetails() && !results?.reading()}
      title={t("background.dialogTitle")}
      dismissLabel={t("common.close")}
      testID="background-work-dialog"
      onOpenChange={(next) => backgroundDetails.set(next)}
      actions={stopButton("background-work-dialog-stop")}
    >
      <If when={thread()}>
        {(owner) => (
          <Each of={work()} key={(item) => item.taskId}>
            {(item) => (
              <ResultSource.Provider value={() => item().itemId ?? ""}>
                <Section work={item()} thread={owner()} onOpen={() => backgroundDetails.set(false)} />
              </ResultSource.Provider>
            )}
          </Each>
        )}
      </If>
    </Dialog>
  );
  return { chip, details };
}

export function userActionChip(): NoticeChip | undefined {
  const waiting = splitWork(currentThread()?.background ?? []).user;
  const [first] = waiting;
  if (!first) return undefined;
  return {
    id: "user-action",
    state: "reply",
    label: t("background.waitingOnYou"),
    note: waiting.length > 1 ? String(waiting.length) : workName(first),
    testID: "background-user-action",
    onPress: () => backgroundDetails.set(true),
  };
}
