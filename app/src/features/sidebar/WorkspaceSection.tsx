import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { toggled } from "../../lib/collections";
import {
  agentsIn,
  allThreads,
  allThreadsOf,
  isScratchThread,
  NO_WORKSPACE,
  scratchProject,
  scratchProjects,
  settingsIn,
  source,
  workspaces,
  agentOf,
  environmentOf,
  isLive,
  LOCAL,
  projectKey,
} from "../../store/session";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { environmentName } from "../../shared/names";
import { currentThread } from "../../store/selection";
import { saveProjectAutoPull } from "../../store/settings";
import { setProjectAgent } from "../../store/threads";
import type { ProjectView, ThreadView } from "../../store/types";
import { IconButton } from "../../ui/IconButton";
import { InlineInput } from "../../ui/InlineInput";
import { isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { ContextMenu, Menu, MenuIconTrigger, MenuItem, MenuSeparator, SubMenu } from "../../ui/Menu";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { openAddProject } from "../newthread/actions";
import { copyText, reportAsync, reveal } from "../../shared/feedback";
import { isRenaming, startRename } from "../../shared/rename";
import { openRepositorySettings } from "../settings/navigation";
import { finishWorkspaceRename, newChat, removeWorkspace } from "./actions";
import { OptionsMenu } from "./OptionsMenu";
import { SectionHeader } from "./SectionHeader";
import { ThreadRow } from "./ThreadRow";
import { childrenOf, listed, sidebarView, sortThreads, visibleLimit, withChildren } from "./view";
import { shortcuts } from "../../shared/shortcuts";

const sectionOpen = signal(true);
const collapsed = signal<Set<string>>(new Set());
const expanded = signal<Set<string>>(new Set());

function currentRootId(): string | null {
  const current = currentThread();
  return current ? (current.parentThreadId ?? current.threadId) : null;
}

function ProjectAutoPullMenu(props: { project: ProjectView }) {
  const envSettings = () => settingsIn(props.project.envId);
  const override = () => envSettings().projectAutoPullOverrides.find(({ projectId }) => projectId === props.project.projectId)?.enabled;
  const label = (enabled: boolean) => enabled ? t("settings.autoPullOn") : t("settings.autoPullOff");
  const save = (enabled: boolean | null) => reportAsync(saveProjectAutoPull(props.project.projectId, enabled, props.project.envId));
  return (
    <SubMenu icon="pull" label={t("settings.autoPull")} value={label(override() ?? envSettings().defaultAutoPull)} testID="workspace-menu-auto-pull">
      <MenuItem checkable checked={override() === undefined} label={t("settings.autoPullDefault", { state: label(envSettings().defaultAutoPull) })}
        disabled={!isLive()} onSelect={() => void save(null)} testID="workspace-auto-pull-default" />
      <MenuItem checkable checked={override() === true} label={t("settings.autoPullOn")}
        disabled={!isLive()} onSelect={() => void save(true)} testID="workspace-auto-pull-on" />
      <MenuItem checkable checked={override() === false} label={t("settings.autoPullOff")}
        disabled={!isLive()} onSelect={() => void save(false)} testID="workspace-auto-pull-off" />
    </SubMenu>
  );
}

function WorkspaceMenu(props: { project: ProjectView }) {
  const fallbackAgent = () => agentOf(settingsIn(props.project.envId).defaultAgentId, props.project.envId)?.name ?? "";
  return (
    <>
      <MenuItem icon="new-chat" label={t("nav.newChat")} disabled={source() === "pending"} onSelect={() => newChat({ envId: props.project.envId, projectId: props.project.projectId })} testID="workspace-menu-new" />
      <If when={props.project.envId === LOCAL}>
        <MenuItem icon="external" label={t("settings.workspace.reveal")} onSelect={() => reveal(props.project.workspaceRoot)} testID="workspace-menu-reveal" />
      </If>
      <MenuItem icon="copy" label={t("workspace.copyPath")} onSelect={() => copyText(props.project.workspaceRoot)} testID="workspace-menu-copy" />
      <MenuItem icon="rename" label={t("settings.workspace.rename")} disabled={!isLive()} onSelect={() => startRename(props.project.projectId, "row")} testID="workspace-menu-rename" />
      <SubMenu
        icon="agent"
        label={t("settings.workspace.agent")}
        value={agentOf(props.project.defaultAgentId, props.project.envId)?.name ?? ""}
        testID="workspace-menu-agent"
      >
        <MenuItem
          checkable
          checked={!props.project.defaultAgentId}
          label={fallbackAgent() ? t("settings.workspace.agentDefaultNamed", { agent: fallbackAgent() }) : t("settings.workspace.agentDefault")}
          disabled={!isLive()}
          onSelect={() => reportAsync(setProjectAgent(props.project, ""))}
        />
        <Each of={agentsIn(props.project.envId).filter((agent) => agent.enabled)} key={(agent) => agent.agentId}>
          {(agent) => (
            <MenuItem
              checkable
              checked={props.project.defaultAgentId === agent().agentId}
              label={agent().name}
              disabled={!isLive()}
              onSelect={() => reportAsync(setProjectAgent(props.project, agent().agentId))}
            />
          )}
        </Each>
      </SubMenu>
      <ProjectAutoPullMenu project={props.project} />
      <MenuItem icon="settings" label={t("settings.repository.projectSettings")} onSelect={() => openRepositorySettings(props.project.envId, props.project.projectId)} testID="workspace-menu-settings" />
      <MenuSeparator />
      <MenuItem
        icon="trash"
        destructive
        label={t("settings.workspace.remove")}
        disabled={!isLive()}
        onSelect={() => void removeWorkspace(props.project)}
        testID="workspace-menu-remove"
      />
    </>
  );
}

function EmptyRow(props: { label: string; indent?: boolean }) {
  return (
    <View class="h-8 justify-center" classList={{ "pl-8 pr-2": props.indent === true, "px-2": props.indent !== true }}>
      <Txt tone="4" lines={1}>
        {props.label}
      </Txt>
    </View>
  );
}

function Threads(props: { id: string; all: ThreadView[]; indent?: boolean }) {
  const roots = () => sortThreads(props.all.filter((thread) => !thread.parentThreadId));
  const shownRoots = () => {
    if (expanded().has(props.id)) return roots();
    const limit = visibleLimit();
    return roots().filter((thread, index) => index < limit || thread.threadId === currentRootId());
  };
  const overflow = () => roots().length > visibleLimit();
  return (
    <If when={props.all.length > 0} else={<EmptyRow label={t("sidebar.noChats")} indent={props.indent} />}>
      <Each of={withChildren(shownRoots(), props.all)} key={(thread) => thread.threadId}>
        {(thread) => <ThreadRow thread={thread()} nested={thread().parentThreadId != null} subthreads={childrenOf(thread(), props.all)} />}
      </Each>
      <If when={overflow()}>
        <ListItem
          testID={`workspace-more-${props.id}`}
          label={expanded().has(props.id) ? t("sidebar.less") : t("sidebar.more")}
          tone="3"
          indent={props.indent}
          onPress={() => expanded.update((current) => toggled(current, props.id))}
        />
      </If>
    </If>
  );
}

function RemoteTag(props: { envId: string }) {
  return (
    <View testID={`workspace-env-${props.envId}`} class="max-w-[96px] flex-row items-center gap-1">
      <EnvIndicator envId={props.envId} />
      <Txt size="small" tone="3" lines={1} shrink>{environmentName(environmentOf(props.envId))}</Txt>
    </View>
  );
}

function Workspace(props: { project: ProjectView }) {
  const id = () => props.project.projectId;
  const open = () => !collapsed().has(id());
  const all = () => listed(allThreadsOf(props.project));
  const row = () => (
    <ListItem
      testID={`workspace-${id()}`}
      label={props.project.name}
      icon={open() ? "folder-open" : "folder"}
      hoverIcon={open() ? "chevron-down" : "chevron-right"}
      trailing={props.project.envId === LOCAL ? undefined : <RemoteTag envId={props.project.envId} />}
      editor={
        isRenaming(id(), "row") ? (
          <InlineInput
            testID={`workspace-rename-${id()}`}
            value={props.project.name}
            label={t("settings.workspace.rename")}
            onDone={(value) => finishWorkspaceRename(props.project, value)}
          />
        ) : undefined
      }
      actions={
        <>
          <Menu
            label={t("settings.workspace.more")}
            align="start"
            width="narrow"
            trigger={<MenuIconTrigger icon="more" size={24} variant="row" testID={`workspace-more-menu-${id()}`} />}
          >
            <WorkspaceMenu project={props.project} />
          </Menu>
          <IconButton
            icon="plus"
            size={24}
            label={t("sidebar.newChatIn", { name: props.project.name })}
            tooltip={<Tip label={t("sidebar.newChatIn", { name: props.project.name })} shortcut={shortcuts.newChat} placement="top" />}
            disabled={source() === "pending"}
            onPress={() => newChat({ envId: props.project.envId, projectId: id() })}
            testID={`workspace-new-${id()}`}
          />
        </>
      }
      onPress={() => collapsed.update((current) => toggled(current, id()))}
    />
  );
  return (
    <View class="w-full gap-1">
      <If when={!isNarrow()} else={row()}>
        <ContextMenu trigger={row()}>
          <WorkspaceMenu project={props.project} />
        </ContextMenu>
      </If>
      <If when={open()}>
        <Threads id={id()} all={all()} indent />
      </If>
    </View>
  );
}

const chatsOpen = signal(true);

export function ChatsSection() {
  const scratch = () => scratchProject();
  const all = () => listed(scratchProjects().flatMap(allThreadsOf));
  return (
    <If when={all().length > 0}>
      <View testID="chats-section" class="gap-1">
        <SectionHeader
          label={t("sidebar.chats")}
          open={chatsOpen()}
          testID="chats-toggle"
          onToggle={() => chatsOpen.set(!chatsOpen())}
          trailing={
            <IconButton
              icon="plus"
              size={24}
              label={t("nav.newChat")}
              tooltip={<Tip label={t("nav.newChat")} placement="top" />}
              disabled={source() === "pending"}
              onPress={() => newChat({ envId: LOCAL, projectId: scratch()?.projectId ?? NO_WORKSPACE })}
              testID="chats-new"
            />
          }
        />
        <If when={chatsOpen()}>
          <Threads id={NO_WORKSPACE} all={all()} />
        </If>
      </View>
    </If>
  );
}

function FlatList() {
  const all = () => listed(allThreads().filter((thread) => !isScratchThread(thread)));
  const roots = () => sortThreads(all().filter((thread) => !thread.parentThreadId));
  return (
    <If when={roots().length > 0} else={<EmptyRow label={t("sidebar.noChats")} />}>
      <Each of={withChildren(roots(), all())} key={(thread) => thread.threadId}>
        {(thread) => <ThreadRow thread={thread()} nested={thread().parentThreadId != null} subthreads={childrenOf(thread(), all())} />}
      </Each>
    </If>
  );
}

export function WorkspaceSection() {
  return (
    <View class="gap-1">
      <SectionHeader
        label={t("sidebar.workspaces")}
        open={sectionOpen()}
        testID="workspaces-toggle"
        onToggle={() => sectionOpen.set(!sectionOpen())}
        trailing={
          <View class="flex-row items-center gap-1">
            <OptionsMenu />
            <If when={isLive()}>
              <IconButton
                icon="workspace-add"
                size={24}
                label={t("new.addProject")}
                tooltip={<Tip label={t("new.addProject")} placement="top" />}
                onPress={openAddProject}
                testID="nav-add-project"
              />
            </If>
          </View>
        }
      />
      <If when={sectionOpen()}>
        <If when={workspaces().length > 0} else={
          <View class="gap-1">
            <EmptyRow label={t("sidebar.noWorkspaces")} />
            <If when={isLive()}>
              <ListItem testID="empty-add-project" icon="workspace-add" label={t("new.addProject")} onPress={openAddProject} />
            </If>
          </View>
        }>
          <If when={sidebarView().grouping === "workspace"} else={<FlatList />}>
            <View class="gap-2">
              <Each of={workspaces()} key={projectKey}>
                {(project) => <Workspace project={project()} />}
              </Each>
            </View>
          </If>
        </If>
      </If>
    </View>
  );
}
