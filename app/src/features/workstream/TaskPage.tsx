import { computed, keymap, signal, untracked, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { formatClock } from "../../i18n/format";
import { watch } from "../../lib/reactive";
import { dialogShown } from "../../ui/Dialog";
import { reportAsync } from "../../shared/feedback";
import { sideFeed } from "../../store/feed";
import { isOnline, threadKey, threadOf } from "../../store/session";
import type { CheckState, TaskCheckView, TaskPageView, TaskQuestionView, TaskRowView, TaskStage, ThreadView } from "../../store/types";
import { answerTask, moveTask, renameTask, startTasks, taskPage, workstreamBook, writeTask } from "../../store/workstreams";
import { chatColumn } from "../../ui/appearance";
import { Button } from "../../ui/Button";
import { corner } from "../../ui/control";
import { ControlRow } from "../../ui/ControlRow";
import { Icon } from "../../ui/Icon";
import { FloatingIconButton, IconButton } from "../../ui/IconButton";
import type { IconName } from "../../ui/icons";
import { InlineInput } from "../../ui/InlineInput";
import { composerGutter, isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { Markdown } from "../../ui/Markdown";
import { Chevron, Pop, Reveal } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { ResultContext, type ResultHost } from "../../ui/Result";
import { SkeletonRows } from "../../ui/Skeleton";
import { floating, type Tone } from "../../ui/styles";
import { pillBarHeight } from "../../ui/TitleBar";
import { Txt } from "../../ui/Txt";
import { prefs } from "../settings/prefs";
import { openLink } from "../thread/open";
import { QuotableText } from "../thread/QuotableText";
import { PlanList } from "../thread/Steps";
import { createPageEditor, PageEditor, StyleMenu } from "./PageEditor";
import { PaneInset, PaneScroll } from "./parts";
import { PostPull } from "./PostParts";
import { eventText, mayStart, partsOf, taskWhy, troubleText } from "./tasks";
import { followWorkingChat, leaveTask, openTask, quoteTask, taskView } from "./taskView";
import { projectViewer, showProjectChat } from "./viewer";

const HEAD = 52;
const clock = (at: number) => formatClock(at, prefs().timeFormat === "12h" ? "12h" : "24h");

const checkLooks: Record<CheckState, { icon: IconName; tone: Tone; label: () => string }> = {
  open: { icon: "pending", tone: "4", label: () => t("task.check.open") },
  claimed: { icon: "check", tone: "3", label: () => t("task.check.claimed") },
  met: { icon: "check-circle", tone: "success", label: () => t("task.check.met") },
  unmet: { icon: "alert-circle", tone: "warning", label: () => t("task.check.unmet") },
};

function Check(props: { check: TaskCheckView; ready: boolean }) {
  const mine = () => props.check.yours && props.check.state !== "met";
  const alone = () => props.ready && !props.check.yours && props.check.state === "claimed";
  const label = () => {
    if (mine()) return t("task.check.yours");
    return alone() ? t("task.check.alone") : look().label();
  };
  const look = () => checkLooks[props.check.state];
  const note = () => {
    const { proof } = props.check;
    if (!mine()) return proof;
    return proof ? t("task.check.yoursProof", { text: proof }) : t("task.check.yours");
  };
  const tone = () => {
    if (!mine()) return look().tone;
    return props.ready ? "warning" : "4";
  };
  return (
    <View class="w-full flex-row items-start gap-2.5" testID="task-check" accessibilityLabel={`${props.check.text}, ${label()}`}>
      <View class="h-5.5 w-4 shrink-0 items-center justify-center">
        <Icon name={mine() ? "person" : look().icon} size={16} tone={tone()} />
      </View>
      <View class="min-w-0 flex-1 gap-0.5">
        <Txt size="step">{props.check.text}</Txt>
        <If when={note()}>{(text) => <Txt size="small" tone={mine() && props.ready ? "warning" : "3"}>{text()}</Txt>}</If>
        <If when={alone()}><Txt size="small" tone="4" testID="task-check-alone">{t("task.check.alone")}</Txt></If>
      </View>
    </View>
  );
}

function Checks(props: { page: TaskPageView; ready: boolean }) {
  return (
    <If when={props.page.checks.length > 0}>
      <View class="w-full gap-2.5" testID="task-checks">
        <Each of={props.page.checks} key={(check) => check.text}>{(check) => <Check check={check()} ready={props.ready} />}</Each>
      </View>
    </If>
  );
}

function Question(props: { project: ThreadView; task: TaskRowView; question: TaskQuestionView }) {
  const answer = (text: string) => void reportAsync(answerTask(props.project, props.task.taskId, text));
  return (
    <View class={`w-full gap-2 bg-surface-1 p-3 ${corner.card}`} testID="task-question">
      <View class="gap-0.5 px-1">
        <Txt size="title" weight="medium">{props.question.title}</Txt>
        <If when={props.question.detail}>{(detail) => <Txt size="small" tone="3">{detail()}</Txt>}</If>
      </View>
      <View class="gap-1.5">
        <Each of={props.question.options} key={(option) => option.label}>
          {(option, index) => (
            <Pressable shape="answer" label={option().label} description={option().detail ?? undefined} disabled={!isOnline(props.project.envId)} testID={`task-option-${index()}`} onPress={() => answer(option().label)}>
              <View class="min-w-0 flex-1">
                <Txt size="title" tone="1">{option().label}</Txt>
                <If when={option().detail}>{(detail) => <Txt size="small" tone="3">{detail()}</Txt>}</If>
              </View>
              <If when={index() === 0 && props.question.options.length > 1}><Txt size="small" tone="3" lines={1}>{t("task.recommended")}</Txt></If>
            </Pressable>
          )}
        </Each>
      </View>
    </View>
  );
}

function Fold(props: { label: string; testID: string; children: JSX.Element }) {
  const open = signal(false);
  return (
    <View class="w-full">
      <Pressable shape="line" label={props.label} expanded={open()} testID={props.testID} onPress={() => open.update((on) => !on)}>
        <View class="h-6 flex-row items-center gap-1">
          <Txt tone="3" hoverTone="1">{props.label}</Txt>
          <Chevron open={open()} size={16} tone="4" />
        </View>
      </Pressable>
      <Reveal animate open={open()} content={<View class="w-full pt-2">{props.children}</View>} />
    </View>
  );
}

function History(props: { project: ThreadView; page: TaskPageView }) {
  return (
    <View class="w-full gap-2" testID="task-history">
      <Each of={props.page.events} key="index">
        {(event) => {
          const chat = () => {
            const { kind, threadId } = event();
            return threadId && (kind === "working" || kind === "reviewing") ? threadOf(threadId, props.project.envId) : undefined;
          };
          return (
            <View class="w-full flex-row items-start gap-3">
              <View class="w-10 shrink-0"><Txt tone="4" tabular lines={1}>{clock(event().at)}</Txt></View>
              <View class="min-w-0 flex-1"><Txt tone={event().kind === "stuck" || event().kind === "sentBack" ? "warning" : "2"}>{eventText(event(), props.page.said)}</Txt></View>
              <If when={chat()}>
                {(thread) => (
                  <Pressable shape="line" label={t("feed.openChat")} testID="task-open-chat" onPress={() => showProjectChat(props.project, thread())}>
                    <Txt tone="3" hoverTone="1" lines={1}>{t("task.seeChat")}</Txt>
                  </Pressable>
                )}
              </If>
            </View>
          );
        }}
      </Each>
    </View>
  );
}

function Steps(props: { chat: ThreadView }) {
  const plan = computed(() => {
    const feed = sideFeed.thread();
    if (!feed || threadKey(feed) !== threadKey(props.chat)) return undefined;
    const id = sideFeed.itemIdsOfKind("plan").at(-1);
    const item = id === undefined ? undefined : sideFeed.item(id);
    return item?.entries.length ? item : undefined;
  });
  return (
    <If when={plan()}>
      {(item) => (
        <View class="w-full gap-2" testID="task-steps">
          <Txt size="small" tone="3">{t("task.now")}</Txt>
          <PlanList value={item()} />
        </View>
      )}
    </If>
  );
}

function Stuck(props: { project: ThreadView; task: TaskRowView; stuck: NonNullable<TaskRowView["stuck"]> }) {
  return (
    <View class={`w-full flex-row items-start gap-2.5 bg-surface-1 p-3 ${corner.card}`} testID="task-stuck">
      <View class="h-5.5 w-4 shrink-0 items-center justify-center"><Icon name="alert-circle" size={16} tone="warning" /></View>
      <View class="min-w-0 flex-1 gap-0.5">
        <Txt size="step">{troubleText(props.stuck.trouble)}</Txt>
        <If when={props.stuck.text}>{(text) => <Txt size="small" tone="3">{text()}</Txt>}</If>
      </View>
      <Button variant="outline" label={t("task.again")} disabled={!isOnline(props.project.envId)} testID="task-again"
        onPress={() => void reportAsync(startTasks(props.project, [props.task.taskId]))} />
    </View>
  );
}

function Words(props: { project: ThreadView; page: TaskPageView }) {
  const link = (url: string, modifiers: Parameters<typeof openLink>[1]) => openLink(url, modifiers, props.project);
  return <If when={props.page.prose}>{(text) => <Markdown text={text()} size="step" testID="task-words" onLinkPress={link} />}</If>;
}

function Pulls(props: { project: ThreadView; task: TaskRowView }) {
  const chat = () => (props.task.chat ? threadOf(props.task.chat, props.project.envId) : undefined);
  const acceptLabel = (thread: ThreadView) => {
    if (!thread.worktreePath || thread.worktreeRemoved) return t("task.accept");
    return props.project.branch ? t("task.mergeInto", { branch: props.project.branch }) : t("task.merge");
  };
  const accept = () => void reportAsync(moveTask(props.project, props.task.taskId, "accept"));
  return (
    <If when={chat()}>
      {(thread) => (
        <>
          <Each of={thread().pullRequests} key={(pr) => pr.url}>{(pr) => <PostPull project={props.project} chat={thread()} pr={pr()} />}</Each>
          <If when={props.task.stage === "ready" && !thread().pullRequests.some((pr) => pr.state === "open")}>
            <View class="flex-row"><Button variant="solid" label={acceptLabel(thread())} disabled={!isOnline(props.project.envId)} testID="task-accept" onPress={accept} /></View>
          </If>
        </>
      )}
    </If>
  );
}

const byStage: Partial<Record<TaskStage, (task: TaskRowView) => string | null | undefined>> = { work: (task) => task.chat, review: (task) => task.reviewer };

function Reading(props: { project: ThreadView; task: TaskRowView; page: TaskPageView; onEdit: () => void }) {
  const out = () => props.task.stage === "ready" || props.task.stage === "done";
  const live = () => {
    if (props.task.stuck) return undefined;
    const id = byStage[props.task.stage]?.(props.task);
    return id ? threadOf(id, props.project.envId) : undefined;
  };
  watch(live, (chat) => {
    followWorkingChat(chat ? { envId: chat.envId, threadId: chat.threadId } : null);
    return () => followWorkingChat(null);
  });
  const page = () => props.page;
  return (
    <View class="w-full gap-5">
      <If when={page().question}>{(question) => <Question project={props.project} task={props.task} question={question()} />}</If>
      <If when={props.task.stuck}>{(stuck) => <Stuck project={props.project} task={props.task} stuck={stuck()} />}</If>
      <If when={out()} else={
        <>
          <Words project={props.project} page={page()} />
          <Checks page={page()} ready={false} />
          <If when={props.task.filling}><SkeletonRows look="line" count={2} label={t("task.filling")} testID="task-filling" /></If>
          <If when={live()}>{(chat) => <Steps chat={chat()} />}</If>
          <If when={props.task.stage === "queue" && page().after.length > 0}>
            <Txt tone="3">{t("task.after", { task: page().after.map((task) => task.title).join(t("task.and")) })}</Txt>
          </If>
          <If when={mayStart(props.task)}>
            <View class="flex-row"><Button variant="solid" label={t("task.start")} disabled={!isOnline(props.project.envId)} testID="task-start"
              onPress={() => void reportAsync(startTasks(props.project, [props.task.taskId]))} /></View>
          </If>
        </>
      }>
        <If when={page().summary}>{(text) => <Markdown text={text()} size="step" testID="task-summary" />}</If>
        <Pulls project={props.project} task={props.task} />
        <Checks page={page()} ready />
        <If when={page().prose}><Fold label={t("task.asked")} testID="task-asked"><Words project={props.project} page={page()} /></Fold></If>
      </If>
      <View class="w-full flex-row items-start gap-3">
        <View class="min-w-0 flex-1"><Fold label={t("task.past")} testID="task-past"><History project={props.project} page={page()} /></Fold></View>
        <ControlRow height={24}><IconButton icon="rename" label={t("task.edit")} tip testID="task-edit" onPress={props.onEdit} /></ControlRow>
      </View>
    </View>
  );
}

function Writing(props: { project: ThreadView; task: TaskRowView; page: TaskPageView; onDone: () => void }) {
  const before = untracked(() => props.page.body);
  const save = () => {
    const next = editor.text();
    if (next.trim() === before.trim()) return props.onDone();
    if (!isOnline(props.project.envId)) return;
    void reportAsync(writeTask(props.project, props.task.taskId, before, next).then((result) => {
      if (result.ok) props.onDone();
      return result;
    }));
  };
  const editor = createPageEditor(before, save);
  return (
    <View class="w-full gap-4" testID="task-writing">
      <PageEditor editor={editor} placeholder={t("task.editPlaceholder")} />
      <ControlRow height={28} spacing="buttons">
        <Button variant="solid" label={t("task.saveText")} disabled={!isOnline(props.project.envId)} testID="task-save" onPress={save} />
        <Button label={t("common.cancel")} testID="task-cancel" onPress={props.onDone} />
        <View class="flex-1" />
        <StyleMenu editor={editor} />
      </ControlRow>
    </View>
  );
}

function Title(props: { project: ThreadView; task: TaskRowView }) {
  const editing = signal(false);
  const done = (title: string | null) => {
    editing.set(false);
    if (title?.trim() && title.trim() !== props.task.title) void reportAsync(renameTask(props.project, props.task.taskId, title.trim()));
  };
  return (
    <If when={editing()} else={
      <Pressable shape="line" label={props.task.title} description={t("task.rename")} testID="task-title" onPress={() => editing.set(true)}>
        <Txt size="title" weight="semibold" lines={1}>{props.task.title}</Txt>
      </Pressable>
    }>
      <InlineInput testID="task-title-input" value={props.task.title} label={t("task.rename")} onDone={done} />
    </If>
  );
}

function Batch(props: { project: ThreadView; note: string; parts: TaskRowView[] }) {
  const ready = () => props.parts.filter(mayStart);
  const online = () => isOnline(props.project.envId);
  const join = () => void reportAsync(moveTask(props.project, props.note, "join"));
  return (
    <View class="w-full gap-4" testID="task-batch">
      <View class="-mx-2 gap-0.5">
        <Each of={props.parts} key={(task) => task.taskId}>
          {(task) => <ListItem edge="content" label={task().title} tone="1" testID={`task-part-${task().taskId}`} trailing={<Txt size="small" tone="3" lines={1}>{taskWhy(task())}</Txt>} onPress={() => openTask(props.project, task().taskId)} />}
        </Each>
      </View>
      <ControlRow height={28} spacing="buttons">
        <If when={ready().length > 0}>
          <Button variant="solid" label={t("task.startBatch")} disabled={!online()} testID="task-start-batch" onPress={() => void reportAsync(startTasks(props.project, ready().map((task) => task.taskId)))} />
        </If>
        <If when={props.parts.length > 1 && props.parts.every((task) => task.stage === "idea")}>
          <Button variant="outline" label={t("task.join")} disabled={!online()} testID="task-join" onPress={join} />
        </If>
      </ControlRow>
    </View>
  );
}

function Sheet(props: { project: ThreadView; title: JSX.Element; children: JSX.Element }) {
  const close = () => leaveTask(props.project);
  watch(() => !dialogShown(), (free) => (free ? keymap.bind({ escape: close }, { when: "always" }) : undefined));
  return (
    <View class="absolute inset-0 z-30" testID="task-page">
      <View class="absolute inset-0 bg-background/70" focusable={false} onPress={close} accessibilityElementsHidden />
      <View class={`min-h-0 w-full flex-1 self-center pb-2 pointer-events-box-none ${composerGutter}`} style={{ maxWidth: chatColumn(), paddingTop: pillBarHeight() + (isNarrow() ? 0 : 4) }}>
        <Pop class={`relative min-h-0 w-full flex-1 overflow-hidden shadow-xl ${corner.bubble} ${floating}`}>
          <PaneInset.Provider value={() => HEAD}>
            <PaneScroll project={props.project} class="px-5 pb-8 pt-1">{props.children}</PaneScroll>
          </PaneInset.Provider>
          <View class="absolute inset-x-0 top-0 z-20 h-13 justify-center pointer-events-box-none">
            <View class="w-full max-w-155 flex-row items-center self-center pl-5 pr-14 pointer-events-box-none">{props.title}</View>
            <View class="absolute inset-y-0 right-3 justify-center"><FloatingIconButton icon="close" label={t("common.close")} testID="task-close" onPress={close} /></View>
          </View>
        </Pop>
      </View>
    </View>
  );
}

function Page(props: { project: ThreadView; taskId: string }) {
  const book = workstreamBook(() => props.project);
  const task = computed(() => book().tasks.find((row) => row.taskId === props.taskId));
  const parts = computed(() => (task() ? [] : partsOf(book().tasks, props.taskId)));
  const page = computed(() => (task() && book() ? taskPage(props.project, props.taskId) : undefined));
  const writing = signal(false);
  let seen = false;
  const there = computed(() => !book().tasksLoaded || !!task() || parts().length > 0);
  watch(there, (known) => {
    if (known) seen = true;
    else if (seen) leaveTask(props.project);
  });
  const host: ResultHost = { reading: () => false, open: () => undefined, copier: () => ({ copied: () => false, copy: () => undefined, copyImage: () => undefined, fromMenu: { text: () => undefined, image: () => undefined } }), quote: ({ value }) => quoteTask(props.project, value) };
  return (
    <If when={task() && page() ? { task: task() as TaskRowView, page: page() as TaskPageView } : undefined} else={
      <If when={parts().length > 0}>
        <Sheet project={props.project} title={<Txt size="title" weight="semibold" lines={1}>{t("task.split", { count: parts().length })}</Txt>}>
          <Batch project={props.project} note={props.taskId} parts={parts()} />
        </Sheet>
      </If>
    }>
      {(shown) => (
        <Sheet project={props.project} title={<Title project={props.project} task={shown().task} />}>
          <ResultContext.Provider value={host}>
            <If when={writing()} else={<QuotableText><Reading project={props.project} task={shown().task} page={shown().page} onEdit={() => writing.set(true)} /></QuotableText>}>
              <Writing project={props.project} task={shown().task} page={shown().page} onDone={() => writing.set(false)} />
            </If>
          </ResultContext.Provider>
        </Sheet>
      )}
    </If>
  );
}

export function TaskPageHost(props: { project: ThreadView }) {
  const view = () => {
    const open = taskView(props.project);
    return open?.kind === "task" && !projectViewer() ? open.taskId : undefined;
  };
  return <Each of={view() ? [view() as string] : []} key={(id) => id}>{(id) => <Page project={props.project} taskId={untracked(id)} />}</Each>;
}
