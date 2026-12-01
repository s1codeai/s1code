import { effect, signal, View, Scroll, type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { t } from "nsh/i18n";
import { formatAge } from "../../i18n/format";
import {
  agents,
  allThreads,
  allThreadsOf,
  currentThread,
  currentThreadId,
  localEnvironment,
  openThread,
  projectOf,
  projects,
  revealPath,
  setProjectAgent,
  settings,
  source,
  startNewThread,
  type EnvironmentView,
  type ProjectView,
  type ThreadView,
} from "../../store/client";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Kbd } from "../../ui/Kbd";
import { isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { ContextMenu, HoverCard, Menu, MenuHeader, MenuItem, MenuSeparator, SubMenu } from "../../ui/Menu";
import { Tip } from "../../ui/Tip";
import { TitleBar } from "../../ui/TitleBar";
import { Txt } from "../../ui/Txt";
import { reportAsync } from "../composer/Composer";
import { pickProject } from "../newthread/actions";
import { openSearch } from "../search/SearchPalette";
import { openSettings, setDrawerOpen, setSettingsOpen } from "../shell/state";
import {
  copyText,
  deleteWithConfirm,
  removeWorkspace,
  renameWithPrompt,
  renameWorkspace,
  toggleArchive,
  togglePin,
} from "./actions";
import { StatusGlyph, stateIcon, stateLabel } from "./StatusGlyph";
import {
  filtersActive,
  isUnread,
  markAllRead,
  markSeen,
  markUnread,
  passesFilter,
  resetFilters,
  rowState,
  rowStates,
  setSidebarView,
  sidebarView,
  sortThreads,
  toggleHidden,
  visibleLimit,
} from "./view";

const sectionOpen = signal(true);
const pinnedOpen = signal(true);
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

function ThreadCard(props: { thread: ThreadView }) {
  const project = () => projectOf(props.thread);
  return (
    <>
      <Txt weight="medium" lines={2}>
        {props.thread.title || t("thread.untitled")}
      </Txt>
      <View class="flex-row items-start gap-2">
        <View class="pt-px">
          <Icon name="folder" size={14} tone="3" />
        </View>
        <View class="min-w-0 flex-1">
          <Txt size="small" tone="2" lines={2}>
            {shortPath(project()?.workspaceRoot ?? "")}
          </Txt>
          <Txt size="small" tone="3" lines={1}>
            {t("sidebar.threadSource", { agent: agentName(props.thread), env: environmentName(localEnvironment()) })}
          </Txt>
        </View>
      </View>
    </>
  );
}

function ThreadMenu(props: { thread: ThreadView }) {
  const live = () => source() === "live";
  return (
    <>
      <MenuItem
        testID="thread-menu-pin"
        icon={props.thread.pinned ? "pin-off" : "pin"}
        label={props.thread.pinned ? t("thread.unpin") : t("thread.pin")}
        disabled={!live()}
        onSelect={() => togglePin(props.thread)}
      />
      <MenuItem testID="thread-menu-rename" icon="pencil" label={t("more.rename")} disabled={!live()} onSelect={() => void renameWithPrompt(props.thread)} />
      <MenuItem
        testID="thread-menu-unread"
        icon="bell"
        label={isUnread(props.thread) ? t("thread.markRead") : t("thread.markUnread")}
        onSelect={() => (isUnread(props.thread) ? markSeen(props.thread) : markUnread(props.thread))}
      />
      <MenuItem testID="thread-menu-copy" icon="copy" label={t("thread.copyTitle")} onSelect={() => copyText(props.thread.title)} />
      <MenuSeparator />
      <MenuItem
        testID="thread-menu-archive"
        icon={props.thread.archived ? "unarchive" : "archive"}
        label={props.thread.archived ? t("thread.unarchive") : t("more.archive")}
        disabled={!live()}
        onSelect={() => toggleArchive(props.thread)}
      />
      <MenuItem
        testID="thread-menu-delete"
        icon="trash"
        destructive
        label={t("thread.delete")}
        disabled={!live()}
        onSelect={() => void deleteWithConfirm(props.thread)}
      />
    </>
  );
}

function ThreadRow(props: { thread: ThreadView; nested?: boolean }) {
  const state = () => rowState(props.thread);
  const child = () => props.thread.parentThreadId != null;
  const menuOpen = signal(false);
  const cardOpen = signal(false);
  const live = () => source() === "live";
  const row = () => (
    <ListItem
      testID={`thread-${props.thread.threadId}`}
      label={props.thread.title || t("thread.untitled")}
      indent={props.nested === true}
      tone={props.thread.archived ? "3" : child() ? "2" : "1"}
      selected={currentThreadId() === props.thread.threadId}
      leading={
        <View class="w-4 shrink-0 items-center">
          <StatusGlyph state={state()} testID={`glyph-${props.thread.threadId}`} />
        </View>
      }
      actions={
        live() && !isNarrow() ? (
          <>
            <IconButton
              icon={props.thread.pinned ? "pin-off" : "pin"}
              size={24}
              iconSize={14}
              label={props.thread.pinned ? t("thread.unpin") : t("thread.pin")}
              tooltip={<Tip label={props.thread.pinned ? t("thread.unpin") : t("thread.pin")} placement="top" />}
              onPress={() => togglePin(props.thread)}
              testID={`thread-pin-${props.thread.threadId}`}
            />
            <IconButton
              icon={props.thread.archived ? "unarchive" : "archive"}
              size={24}
              iconSize={14}
              label={props.thread.archived ? t("thread.unarchive") : t("more.archive")}
              tooltip={<Tip label={props.thread.archived ? t("thread.unarchive") : t("more.archive")} placement="top" />}
              onPress={() => toggleArchive(props.thread)}
              testID={`thread-archive-${props.thread.threadId}`}
            />
          </>
        ) : undefined
      }
      trailing={
        <Txt size="small" tone="4" tabular>
          {formatAge(props.thread.updatedAt, Date.now(), true)}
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
            <ThreadCard thread={props.thread} />
          </HoverCard>
        }
      >
        <ThreadMenu thread={props.thread} />
      </ContextMenu>
    </If>
  );
}

function withChildren(roots: ThreadView[], all: ThreadView[]): ThreadView[] {
  return roots.flatMap((root) => [root, ...all.filter((thread) => thread.parentThreadId === root.threadId)]);
}

function currentRootId(): string | null {
  const current = currentThread();
  return current ? (current.parentThreadId ?? current.threadId) : null;
}

function WorkspaceMenu(props: { project: ProjectView }) {
  const live = () => source() === "live";
  const fallbackAgent = () => agents().find((agent) => agent.agentId === settings().defaultAgentId)?.name ?? "";
  return (
    <>
      <MenuItem icon="compose" label={t("nav.newChat")} disabled={!live()} onSelect={() => newChat(props.project.projectId)} testID="workspace-menu-new" />
      <MenuItem icon="external" label={t("settings.workspace.reveal")} onSelect={() => revealPath(props.project.workspaceRoot)} testID="workspace-menu-reveal" />
      <MenuItem icon="copy" label={t("workspace.copyPath")} onSelect={() => copyText(props.project.workspaceRoot)} testID="workspace-menu-copy" />
      <MenuItem icon="pencil" label={t("settings.workspace.rename")} disabled={!live()} onSelect={() => void renameWorkspace(props.project)} testID="workspace-menu-rename" />
      <SubMenu
        icon="cube"
        label={t("settings.workspace.agent")}
        value={agents().find((agent) => agent.agentId === props.project.defaultAgentId)?.name ?? ""}
        testID="workspace-menu-agent"
      >
        <MenuItem
          checkable
          checked={!props.project.defaultAgentId}
          label={fallbackAgent() ? t("settings.workspace.agentDefaultNamed", { agent: fallbackAgent() }) : t("settings.workspace.agentDefault")}
          disabled={!live()}
          onSelect={() => reportAsync(setProjectAgent(props.project, ""))}
        />
        <Each of={agents().filter((agent) => agent.enabled)} key={(agent) => agent.agentId}>
          {(agent) => (
            <MenuItem
              checkable
              checked={props.project.defaultAgentId === agent().agentId}
              label={agent().name}
              disabled={!live()}
              onSelect={() => reportAsync(setProjectAgent(props.project, agent().agentId))}
            />
          )}
        </Each>
      </SubMenu>
      <MenuItem icon="sliders" label={t("workspace.settings")} onSelect={() => openSettings("workspaces")} testID="workspace-menu-settings" />
      <MenuSeparator />
      <MenuItem
        icon="trash"
        destructive
        label={t("settings.workspace.remove")}
        disabled={!live()}
        onSelect={() => void removeWorkspace(props.project)}
        testID="workspace-menu-remove"
      />
    </>
  );
}

function MoreButton(props: { testID: string }) {
  return (
    <View testID={props.testID} class="group size-6 items-center justify-center rounded-(--radius-row) hover:bg-surface-3 aria-expanded:bg-surface-3">
      <Icon name="more" size={14} tone="3" hoverTone="1" />
    </View>
  );
}

function Workspace(props: { project: ProjectView }) {
  const id = () => props.project.projectId;
  const open = () => !collapsed().has(id());
  const all = () => allThreadsOf(props.project).filter((thread) => !thread.pinned && passesFilter(thread));
  const roots = () => sortThreads(all().filter((thread) => !thread.parentThreadId));
  const shownRoots = () => {
    if (expanded().has(id())) return roots();
    const limit = visibleLimit();
    return roots().filter((thread, index) => index < limit || thread.threadId === currentRootId());
  };
  const overflow = () => roots().length > visibleLimit();
  const row = () => (
    <ListItem
      testID={`workspace-${id()}`}
      label={props.project.name}
      icon={open() ? "folder-open" : "folder"}
      hoverIcon={open() ? "chevron-down" : "chevron-right"}
      actions={
        <>
          <Menu label={t("settings.workspace.more")} align="start" width="narrow" trigger={<MoreButton testID={`workspace-more-menu-${id()}`} />}>
            <WorkspaceMenu project={props.project} />
          </Menu>
          <IconButton
            icon="plus"
            size={24}
            iconSize={14}
            label={t("sidebar.newChatIn", { name: props.project.name })}
            tooltip={<Tip label={t("sidebar.newChatIn", { name: props.project.name })} shortcut="mod+n" placement="top" />}
            disabled={source() !== "live"}
            onPress={() => newChat(id())}
            testID={`workspace-new-${id()}`}
          />
        </>
      }
      onPress={() => collapsed.update((current) => toggled(current, id()))}
    />
  );
  return (
    <View class="w-full gap-0.5">
      <If when={!isNarrow()} else={row()}>
        <ContextMenu trigger={row()}>
          <WorkspaceMenu project={props.project} />
        </ContextMenu>
      </If>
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
          <Each of={withChildren(shownRoots(), all())} key={(thread) => thread.threadId}>
            {(thread) => <ThreadRow thread={thread()} nested={thread().parentThreadId != null} />}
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

function FlatList() {
  const all = () => allThreads().filter((thread) => !thread.pinned && passesFilter(thread));
  const roots = () => sortThreads(all().filter((thread) => !thread.parentThreadId));
  return (
    <If
      when={roots().length > 0}
      else={
        <View class="h-[30px] justify-center px-2">
          <Txt tone="4" lines={1}>
            {t("sidebar.noChats")}
          </Txt>
        </View>
      }
    >
      <Each of={withChildren(roots(), all())} key={(thread) => thread.threadId}>
        {(thread) => <ThreadRow thread={thread()} nested={thread().parentThreadId != null} />}
      </Each>
    </If>
  );
}

function groupingLabel(): string {
  return sidebarView().grouping === "none" ? t("sidebar.grouping.none") : t("sidebar.grouping.workspace");
}

function orderingLabel(): string {
  return sidebarView().ordering === "created" ? t("sidebar.ordering.created") : t("sidebar.ordering.updated");
}

function showLabel(): string {
  switch (sidebarView().show) {
    case "ten":
      return t("sidebar.show.ten");
    case "all":
      return t("sidebar.show.all");
    default:
      return t("sidebar.show.five");
  }
}

function OptionsMenu() {
  return (
    <Menu
      testID="sidebar-options"
      label={t("sidebar.options")}
      align="start"
      width="default"
      trigger={
        <View
          testID="sidebar-options"
          class="group size-6 items-center justify-center rounded-(--radius-row) hover:bg-surface-2 aria-expanded:bg-surface-3"
          classList={{ "bg-surface-2": filtersActive() }}
        >
          <Icon name="filter" size={14} tone={filtersActive() ? "1" : "3"} hoverTone="1" />
        </View>
      }
    >
      <SubMenu label={t("sidebar.grouping")} value={groupingLabel()} testID="sidebar-grouping">
        <MenuItem checkable checked={sidebarView().grouping === "workspace"} label={t("sidebar.grouping.workspace")} onSelect={() => setSidebarView({ grouping: "workspace" })} testID="sidebar-grouping-workspace" />
        <MenuItem checkable checked={sidebarView().grouping === "none"} label={t("sidebar.grouping.none")} onSelect={() => setSidebarView({ grouping: "none" })} testID="sidebar-grouping-none" />
      </SubMenu>
      <SubMenu label={t("sidebar.ordering")} value={orderingLabel()} testID="sidebar-ordering">
        <MenuItem checkable checked={sidebarView().ordering === "updated"} label={t("sidebar.ordering.updated")} onSelect={() => setSidebarView({ ordering: "updated" })} />
        <MenuItem checkable checked={sidebarView().ordering === "created"} label={t("sidebar.ordering.created")} onSelect={() => setSidebarView({ ordering: "created" })} />
      </SubMenu>
      <SubMenu label={t("sidebar.show")} value={showLabel()} testID="sidebar-show">
        <MenuItem checkable checked={sidebarView().show === "five"} label={t("sidebar.show.five")} onSelect={() => setSidebarView({ show: "five" })} />
        <MenuItem checkable checked={sidebarView().show === "ten"} label={t("sidebar.show.ten")} onSelect={() => setSidebarView({ show: "ten" })} />
        <MenuItem checkable checked={sidebarView().show === "all"} label={t("sidebar.show.all")} onSelect={() => setSidebarView({ show: "all" })} />
      </SubMenu>
      <MenuSeparator />
      <MenuHeader label={t("sidebar.filters")} action={filtersActive() ? t("sidebar.reset") : undefined} onAction={resetFilters} testID="sidebar-filters-reset" />
      <SubMenu label={t("sidebar.status")} dot={sidebarView().hidden.length > 0} testID="sidebar-status">
        <Each of={rowStates}>
          {(state) => (
            <MenuItem
              testID={`sidebar-status-${state()}`}
              checkable
              closeOnSelect={false}
              checked={!sidebarView().hidden.includes(state())}
              leading={<Icon name={stateIcon(state())} size={14} tone="2" />}
              label={stateLabel(state())}
              onSelect={() => toggleHidden(state())}
            />
          )}
        </Each>
      </SubMenu>
      <MenuItem
        testID="sidebar-archived"
        leading={<Icon name="archive" size={14} tone="2" />}
        checkable
        checked={sidebarView().archived}
        label={t("sidebar.archived")}
        onSelect={() => setSidebarView({ archived: !sidebarView().archived })}
      />
      <MenuSeparator />
      <MenuItem testID="sidebar-mark-read" icon="check-circle" label={t("sidebar.markAllRead")} onSelect={markAllRead} />
    </Menu>
  );
}

function SectionHeader(props: { label: string; open: boolean; testID: string; onToggle: () => void; trailing?: JSX.Element }) {
  const hovered = signal(false);
  return (
    <View
      class="mt-4 h-[26px] flex-row items-center pl-[9px] pr-[2px]"
      onMouseEnter={() => hovered.set(true)}
      onMouseLeave={() => hovered.set(false)}
    >
      <BaseButton
        testID={props.testID}
        accessibilityLabel={props.label}
        onPress={props.onToggle}
        class="group h-full min-w-0 flex-1 flex-row items-center gap-1 rounded-sm focus-visible:ring-2 focus-visible:ring-focus"
      >
        <Txt tone="3" hoverTone="2" lines={1}>
          {props.label}
        </Txt>
        <If when={hovered() || !props.open}>
          <Icon name={props.open ? "chevron-down" : "chevron-right"} size={12} tone="4" hoverTone="2" />
        </If>
      </BaseButton>
      {props.trailing}
    </View>
  );
}

function Pinned() {
  const pinned = () =>
    allThreads()
      .filter((thread) => thread.pinned && passesFilter(thread))
      .sort((a, b) => (b.pinnedAt ?? 0) - (a.pinnedAt ?? 0));
  return (
    <If when={pinned().length > 0}>
      <SectionHeader label={t("sidebar.pinned")} open={pinnedOpen()} testID="pinned-toggle" onToggle={() => pinnedOpen.set(!pinnedOpen())} />
      <If when={pinnedOpen()}>
        <Each of={pinned()} key={(thread) => thread.threadId}>
          {(thread) => <ThreadRow thread={thread()} />}
        </Each>
      </If>
    </If>
  );
}

function Workspaces() {
  return (
    <>
      <SectionHeader
        label={t("sidebar.workspaces")}
        open={sectionOpen()}
        testID="workspaces-toggle"
        onToggle={() => sectionOpen.set(!sectionOpen())}
        trailing={
          <View class="flex-row items-center gap-0.5">
            <OptionsMenu />
            <If when={source() === "live"}>
              <IconButton
                icon="folder-plus"
                size={24}
                iconSize={14}
                label={t("sidebar.openWorkspace")}
                tooltip={<Tip label={t("sidebar.openWorkspace")} placement="top" />}
                onPress={pickProject}
                testID="nav-add-project"
              />
            </If>
          </View>
        }
      />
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
          <If when={sidebarView().grouping === "workspace"} else={<FlatList />}>
            <Each of={projects()} key={(project) => project.projectId}>
              {(project) => <Workspace project={project()} />}
            </Each>
          </If>
        </If>
      </If>
    </>
  );
}

export function Sidebar() {
  effect(() => {
    const current = currentThread();
    if (current) markSeen(current);
  });
  return (
    <View testID="sidebar" class="h-full w-full flex-col gap-0.5 bg-sidebar px-2 pb-2">
      <TitleBar />
      <View class="h-1.5" />
      <ListItem
        testID="nav-new"
        tall
        icon="compose"
        label={t("nav.newChat")}
        selected={currentThreadId() === null}
        disabled={source() !== "live"}
        hint={<Kbd keys="mod+n" />}
        onPress={() => newChat()}
      />
      <ListItem
        testID="nav-search"
        tall
        icon="search"
        label={t("nav.search")}
        hint={<Kbd keys="mod+k" />}
        onPress={() => {
          setDrawerOpen(false);
          openSearch();
        }}
      />
      <Scroll class="flex-1" contentClass="gap-0.5 pb-1.5">
        <Pinned />
        <Workspaces />
      </Scroll>
      <ListItem
        testID="nav-settings"
        tall
        icon="sliders"
        label={t("nav.settings")}
        hint={<Kbd keys="mod+," />}
        onPress={() => {
          setDrawerOpen(false);
          setSettingsOpen(true);
        }}
      />
    </View>
  );
}
