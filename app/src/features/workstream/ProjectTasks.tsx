import { computed, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { confirmAndRun } from "../../shared/confirm";
import { reportAsync } from "../../shared/feedback";
import { nextFrame } from "../../lib/timers";
import { foldTasks, moreTasks, taskFold, taskLimit, type TaskSection } from "../../shared/projectPanel";
import { isOnline, threadKey } from "../../store/session";
import type { TaskGroup, TaskRowView, TaskStep, ThreadView } from "../../store/types";
import { moveTask, startTasks, workstreamBook } from "../../store/workstreams";
import { Button } from "../../ui/Button";
import { Glyph } from "../../ui/Glyph";
import type { IconName } from "../../ui/icons";
import { isNarrow } from "../../ui/layout";
import { ListItem, NavRows } from "../../ui/ListItem";
import { ContextMenu, Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { Txt } from "../../ui/Txt";
import { SectionBody, SectionHeader } from "../sidebar/SectionHeader";
import { membersOf } from "../workbench/AgentCrew";
import { chatRows } from "./groups";
import { taskItem } from "./items";
import { Empty, PaneBar, PaneScroll, Waiting } from "./parts";
import { ChatRow } from "./ProjectChats";
import { talkAbout } from "./talk";
import { chatsOfTasks, groupLabels, inGroup, mayStart, shownRows, TASK_MORE, TASK_ROWS, taskGroups, taskWhy } from "./tasks";
import { isTaskOpen, leaveTask, openTask, startTask } from "./taskView";

const dropAsked = (project: ThreadView, task: TaskRowView) => confirmAndRun({
  title: t("task.dropTitle"),
  body: t("task.dropBody", { title: task.title }),
  action: t("task.drop"),
  destructive: true,
}, () => {
  if (isTaskOpen(project, task.taskId)) leaveTask(project);
  return moveTask(project, task.taskId, "drop");
});

const steps: Record<Exclude<TaskStep, "drop" | "accept" | "join">, { icon: IconName; label: () => string; fits: (task: TaskRowView) => boolean }> = {
  first: { icon: "arrow-up", label: () => t("task.first"), fits: (task) => task.stage === "queue" },
  shelve: { icon: "pause", label: () => t("task.shelve"), fits: (task) => task.stage === "queue" || task.stage === "work" || task.stage === "review" },
};

export function TaskMenu(props: { project: ThreadView; task: TaskRowView }) {
  const online = () => isOnline(props.project.envId);
  const move = (step: TaskStep) => () => void reportAsync(moveTask(props.project, props.task.taskId, step));
  return (
    <>
      <If when={mayStart(props.task)}>
        <MenuItem icon="play" label={t("task.start")} disabled={!online()} testID="task-menu-start" onSelect={() => void reportAsync(startTasks(props.project, [props.task.taskId]))} />
      </If>
      <Each of={(["first", "shelve"] as const).filter((step) => steps[step].fits(props.task))}>
        {(step) => <MenuItem icon={steps[step()].icon} label={steps[step()].label()} disabled={!online()} testID={`task-menu-${step()}`} onSelect={move(step())} />}
      </Each>
      <MenuItem icon="chat" label={t("talk.short")} testID="task-menu-talk" onSelect={() => talkAbout(props.project, taskItem(props.task))} />
      <MenuSeparator />
      <MenuItem icon="trash" destructive label={t("task.drop")} asks disabled={!online()} testID="task-menu-drop" onSelect={() => void dropAsked(props.project, props.task)} />
    </>
  );
}

function State(props: { task: TaskRowView }) {
  const why = () => taskWhy(props.task);
  return (
    <View class="flex-row items-center gap-1.5">
      <If when={why()}><Txt size="small" tone={props.task.group === "you" ? "warning" : "3"} lines={1}>{why()}</Txt></If>
      <If when={props.task.group === "working" || props.task.filling}><Glyph kind="focus" pulse label={props.task.filling ? t("task.filling") : t("task.group.working")} /></If>
    </View>
  );
}

function TaskRow(props: { project: ThreadView; task: TaskRowView }) {
  const menu = () => <TaskMenu project={props.project} task={props.task} />;
  return (
    <ContextMenu trigger={
      <ListItem testID={`project-task-${props.task.taskId}`} label={props.task.title} tone={props.task.group === "done" ? "3" : "2"} selected={isTaskOpen(props.project, props.task.taskId)}
        accessory={<If when={isNarrow()}><State task={props.task} /></If>}
        trailing={<State task={props.task} />}
        actions={<Menu label={t("thread.more")} align="end" trigger={<MenuIconTrigger icon="more" testID={`project-task-menu-${props.task.taskId}`} />}>{menu()}</Menu>}
        onPress={() => openTask(props.project, props.task.taskId)} />
    }>
      {menu()}
    </ContextMenu>
  );
}

function Section(props: { project: ThreadView; id: TaskSection; label: string; count: number; alone?: boolean; trailing?: JSX.Element; onOpen?: () => void; children: JSX.Element }) {
  const open = () => taskFold(props.project, props.id, props.alone);
  return (
    <View class="w-full pb-2" testID={`tasks-${props.id}`}>
      <SectionHeader label={props.label} open={open()} count={props.count} testID={`tasks-${props.id}-toggle`} trailing={props.trailing}
        onToggle={() => {
          foldTasks(props.project, props.id, !open());
          if (!open()) return;
          props.onOpen?.();
        }} />
      <SectionBody open={open()} count={props.count}>{props.children}</SectionBody>
    </View>
  );
}

function More(props: { project: ThreadView; id: TaskSection; hidden: number }) {
  return (
    <If when={props.hidden > 0}>
      <ListItem testID={`tasks-${props.id}-more`} label={t("sidebar.showMore", { count: props.hidden })} tone="3" onPress={() => moreTasks(props.project, props.id, TASK_MORE)} />
    </If>
  );
}

function Group(props: { project: ThreadView; group: TaskGroup; tasks: TaskRowView[]; total?: number; onOpen?: () => void }) {
  const shown = computed(() => shownRows(props.tasks, TASK_ROWS + taskLimit(props.project, props.group), (task) => isTaskOpen(props.project, task.taskId) || (!!task.note && isTaskOpen(props.project, task.note))));
  const ready = () => (props.group === "idea" ? props.tasks.filter(mayStart) : []);
  const several = () => ready().length > 1 && taskFold(props.project, props.group);
  const startAll = () => (
    <If when={several()}>
      <Button quiet="3" label={t("task.startAll")} disabled={!isOnline(props.project.envId)} testID="tasks-start-all"
        onPress={() => void reportAsync(startTasks(props.project, ready().map((task) => task.taskId)))} />
    </If>
  );
  return (
    <If when={props.tasks.length > 0}>
      <Section project={props.project} id={props.group} label={groupLabels[props.group]()} count={props.total ?? props.tasks.length}
        trailing={startAll()} onOpen={props.onOpen}>
        <Each of={shown().rows} key={(task) => task.taskId}>{(task) => <TaskRow project={props.project} task={task()} />}</Each>
        <More project={props.project} id={props.group} hidden={shown().hidden} />
      </Section>
    </If>
  );
}

function OtherChats(props: { project: ThreadView; alone: boolean; taken: ReadonlySet<string>; stopped: (threadId: string) => ReturnType<typeof stoppedIn> }) {
  const rows = computed(() => {
    const members = membersOf(props.project).filter(({ thread }) => !props.taken.has(thread.threadId));
    return [...chatRows(members, "open"), ...chatRows(members, "done")];
  });
  const limit = () => TASK_ROWS + taskLimit(props.project, "chats");
  return (
    <If when={rows().length > 0}>
      <Section project={props.project} id="chats" label={props.alone ? t("workstream.tab.chats") : t("task.otherChats")} count={rows().length} alone={props.alone}>
        <Each of={rows().slice(0, limit())} key={(row) => threadKey(row.member.thread)}>
          {(row) => <ChatRow project={props.project} member={row().member} group={row().group} stopped={props.stopped(row().member.thread.threadId)} />}
        </Each>
        <More project={props.project} id="chats" hidden={Math.max(0, rows().length - limit())} />
      </Section>
    </If>
  );
}

const stoppedIn = (book: ReturnType<ReturnType<typeof workstreamBook>>, threadId: string) => book.stopped.find((entry) => entry.threadId === threadId);

export function ProjectTasks(props: { project: ThreadView }) {
  const book = workstreamBook(() => props.project);
  const tasks = () => book().tasks;
  const done = computed(() => inGroup(tasks(), "done"));
  const taken = computed(() => chatsOfTasks(tasks()));
  const none = () => tasks().length === 0 && membersOf(props.project).length === 0;
  let end: ViewRef | undefined;
  const showEnd = () => nextFrame(() => end?.reveal({ vertical: "end" }));
  const head = () => (
    <PaneBar actions={<Button icon="plus" quiet="3" label={t("task.new")} testID="project-task-new" onPress={() => startTask(props.project)} />}><View class="flex-1" /></PaneBar>
  );
  return (
    <PaneScroll project={props.project} testID="project-tasks" class="px-2 pb-4" head={head()} place={`project-tasks:${threadKey(props.project)}`}>
      <Waiting loaded={book().tasksLoaded} error={book().error}>
        <If when={!none()} else={
          <Empty title={t("task.none")} text={t("task.noneHint")} testID="project-tasks-empty" />
        }>
          <NavRows.Provider value={true}>
            <Each of={taskGroups}>{(group) => <Group project={props.project} group={group()} tasks={inGroup(tasks(), group())} />}</Each>
            <OtherChats project={props.project} alone={tasks().length === 0} taken={taken()} stopped={(threadId) => stoppedIn(book(), threadId)} />
            <View class="min-h-0 flex-1" />
            <View ref={(view) => { end = view; }} class="w-full"><Group project={props.project} group="done" tasks={done()} total={Math.max(book().tasksDone, done().length)} onOpen={showEnd} /></View>
          </NavRows.Provider>
        </If>
      </Waiting>
    </PaneScroll>
  );
}
