import { keymap, signal, View, Scroll } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { t } from "nsh/i18n";
import { formatAge } from "../../i18n/format";
import {
  agents,
  approvalsFor,
  currentThread,
  currentThreadId,
  localEnvironment,
  openThread,
  projects,
  source,
  startNewThread,
  threadStatus,
  threadsOf,
  type EnvironmentView,
  type ProjectView,
  type ThreadView,
} from "../../store/client";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { ContextMenu, HoverCard, MenuItem } from "../../ui/Menu";
import { Tip } from "../../ui/Tip";
import { TitleBar } from "../../ui/TitleBar";
import { Txt } from "../../ui/Txt";
import { pickProject } from "../newthread/actions";
import { openSearch } from "../search/SearchPalette";
import { archiveWithConfirm } from "../shell/archive";
import { setDrawerOpen, setSettingsOpen } from "../shell/state";
import { planReady, StatusGlyph } from "./StatusGlyph";

const visibleThreads = 5;

const sectionOpen = signal(true);
const collapsed = signal<Set<string>>(new Set());
const expanded = signal<Set<string>>(new Set());

function toggled(current: Set<string>, id: string): Set<string> {
  const next = new Set(current);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  return next;
}

export function environmentName(env: EnvironmentView | undefined): string {
  if (!env || env.kind === "local") return t("env.local");
  return env.name;
}

function newChat(projectId?: string) {
  setDrawerOpen(false);
  startNewThread(projectId);
}

function shortPath(path: string): string {
  return path.replace(/^\/(Users|home)\/[^/]+(?=\/|$)/, "~");
}

function agentName(thread: ThreadView): string {
  return agents().find((agent) => agent.agentId === thread.agentId)?.name ?? thread.agentId;
}

function ThreadCard(props: { thread: ThreadView; project: ProjectView }) {
  return (
    <>
      <Txt weight="medium" lines={2}>
        {props.thread.title}
      </Txt>
      <View class="flex-row items-start gap-2">
        <View class="pt-px">
          <Icon name="folder" size={14} tone="3" />
        </View>
        <View class="min-w-0 flex-1">
          <Txt size="small" tone="2" lines={2}>
            {shortPath(props.project.workspaceRoot)}
          </Txt>
          <Txt size="small" tone="3" lines={1}>
            {t("sidebar.threadSource", { agent: agentName(props.thread), env: environmentName(localEnvironment()) })}
          </Txt>
        </View>
      </View>
    </>
  );
}

function ThreadRow(props: { thread: ThreadView; project: ProjectView }) {
  const status = () => threadStatus(props.thread);
  const pending = () => approvalsFor(props.thread.threadId).length > 0;
  const plan = () => planReady(status(), props.thread.interactionMode, pending());
  const child = () => props.thread.parentThreadId != null;
  const menuOpen = signal(false);
  const cardOpen = signal(false);
  const archive = () => void archiveWithConfirm(props.thread);
  const row = () => (
    <ListItem
      testID={`thread-${props.thread.threadId}`}
      label={props.thread.title}
      indent={child()}
      tone={child() ? "2" : "1"}
      selected={currentThreadId() === props.thread.threadId}
      tooltip={plan() ? <Tip label={t("sidebar.planReady")} placement="right" /> : undefined}
      leading={
        <View class="w-4 shrink-0 items-center">
          <StatusGlyph status={status()} pending={pending()} planReady={plan()} testID={`glyph-${props.thread.threadId}`} />
        </View>
      }
      actions={
        source() === "live" && !isNarrow() ? (
          <IconButton
            icon="archive"
            size={24}
            iconSize={14}
            label={t("more.archive")}
            tooltip={<Tip label={t("more.archive")} placement="top" />}
            onPress={archive}
            testID={`thread-archive-${props.thread.threadId}`}
          />
        ) : undefined
      }
      trailing={
        <Txt size="small" tone="4" tabular>
          {formatAge(props.thread.updatedAt, Date.now())}
        </Txt>
      }
      onPress={() => {
        cardOpen.set(false);
        openThread(props.thread.threadId, props.thread.envId);
        setDrawerOpen(false);
      }}
    />
  );
  return (
    <If when={!isNarrow()} else={row()}>
      <ContextMenu
        onOpenChange={(open) => {
          menuOpen.set(open);
          if (open) cardOpen.set(false);
        }}
        trigger={
          <HoverCard open={cardOpen() && !menuOpen()} onOpenChange={(open) => cardOpen.set(open)} trigger={row()}>
            <ThreadCard thread={props.thread} project={props.project} />
          </HoverCard>
        }
      >
        <MenuItem
          testID="thread-menu-archive"
          icon="archive"
          label={t("more.archive")}
          disabled={source() !== "live"}
          onSelect={archive}
        />
      </ContextMenu>
    </If>
  );
}

function Workspace(props: { project: ProjectView }) {
  const id = () => props.project.projectId;
  const open = () => !collapsed().has(id());
  const all = () => threadsOf(props.project);
  const roots = () => all().filter((thread) => !thread.parentThreadId);
  const currentRoot = () => {
    const current = currentThread();
    return current ? (current.parentThreadId ?? current.threadId) : null;
  };
  const shownRoots = () => {
    if (expanded().has(id())) return roots();
    return roots().filter((thread, index) => index < visibleThreads || thread.threadId === currentRoot());
  };
  const ordered = () =>
    shownRoots().flatMap((root) => [root, ...all().filter((thread) => thread.parentThreadId === root.threadId)]);
  const overflow = () => roots().length > visibleThreads;
  return (
    <View class="w-full">
      <ListItem
        testID={`workspace-${id()}`}
        label={props.project.name}
        icon={open() ? "folder-open" : "folder"}
        hoverIcon={open() ? "chevron-down" : "chevron-right"}
        actions={
          <IconButton
            icon="plus"
            size={24}
            label={t("sidebar.newChatIn", { name: props.project.name })}
            tooltip={<Tip label={t("sidebar.newChatIn", { name: props.project.name })} placement="top" />}
            disabled={source() !== "live"}
            onPress={() => newChat(id())}
            testID={`workspace-new-${id()}`}
          />
        }
        onPress={() => collapsed.update((current) => toggled(current, id()))}
      />
      <If when={open()}>
        <If
          when={all().length > 0}
          else={
            <View class="h-[30px] justify-center pl-8 pr-2">
              <Txt tone="4" lines={1}>
                {t("sidebar.noChats")}
              </Txt>
            </View>
          }
        >
          <Each of={ordered()} key={(thread) => thread.threadId}>
            {(thread) => <ThreadRow thread={thread()} project={props.project} />}
          </Each>
          <If when={overflow()}>
            <ListItem
              testID={`workspace-more-${id()}`}
              label={expanded().has(id()) ? t("sidebar.less") : t("sidebar.more")}
              tone="3"
              indent
              onPress={() => expanded.update((current) => toggled(current, id()))}
            />
          </If>
        </If>
      </If>
    </View>
  );
}

function SectionHeader() {
  const hovered = signal(false);
  return (
    <View
      class="mt-4 h-[30px] flex-row items-center pl-2 pr-[3px]"
      onMouseEnter={() => hovered.set(true)}
      onMouseLeave={() => hovered.set(false)}
    >
      <BaseButton
        testID="workspaces-toggle"
        accessibilityLabel={t("sidebar.workspaces")}
        onPress={() => sectionOpen.set(!sectionOpen())}
        class="group h-full min-w-0 flex-1 flex-row items-center gap-1 rounded-sm focus-visible:ring-2 focus-visible:ring-focus"
      >
        <Txt tone="3" hoverTone="1" lines={1}>
          {t("sidebar.workspaces")}
        </Txt>
        <If when={hovered() || !sectionOpen()}>
          <Icon name={sectionOpen() ? "chevron-down" : "chevron-right"} size={12} tone="4" hoverTone="2" />
        </If>
      </BaseButton>
      <If when={source() === "live"}>
        <IconButton
          icon="folder-plus"
          size={24}
          label={t("sidebar.openWorkspace")}
          tooltip={<Tip label={t("sidebar.openWorkspace")} placement="top" />}
          onPress={pickProject}
          testID="nav-add-project"
        />
      </If>
    </View>
  );
}

function Hint(props: { keys: string }) {
  return (
    <If when={!isNarrow()}>
      <Txt size="small" tone="4">
        {keymap.label(props.keys)}
      </Txt>
    </If>
  );
}

export function Sidebar() {
  return (
    <View testID="sidebar" class="h-full w-full flex-col bg-sidebar px-2 pb-2">
      <TitleBar />
      <ListItem
        testID="nav-new"
        icon="compose"
        label={t("nav.newChat")}
        selected={currentThreadId() === null}
        disabled={source() !== "live"}
        trailing={<Hint keys="mod+n" />}
        onPress={() => newChat()}
      />
      <ListItem
        testID="nav-search"
        icon="search"
        label={t("nav.search")}
        trailing={<Hint keys="mod+k" />}
        onPress={() => {
          setDrawerOpen(false);
          openSearch();
        }}
      />
      <Scroll class="flex-1" contentClass="pb-1.5">
        <SectionHeader />
        <If when={sectionOpen()}>
          <If
            when={projects().length > 0}
            else={
              <View class="h-[30px] justify-center px-2">
                <Txt tone="4" lines={1}>
                  {t("sidebar.noWorkspaces")}
                </Txt>
              </View>
            }
          >
            <Each of={projects()} key={(project) => project.projectId}>
              {(project) => <Workspace project={project()} />}
            </Each>
          </If>
        </If>
      </Scroll>
      <ListItem
        testID="nav-settings"
        icon="sliders"
        label={t("nav.settings")}
        onPress={() => {
          setDrawerOpen(false);
          setSettingsOpen(true);
        }}
      />
    </View>
  );
}
