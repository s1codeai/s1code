import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { agents, allThreads, allThreadsOf, currentThread, projects, setProjectAgent, settings, source, type ProjectView } from "../../store/client";
import { IconButton } from "../../ui/IconButton";
import { InlineInput } from "../../ui/InlineInput";
import { isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { ContextMenu, Menu, MenuIconTrigger, MenuItem, MenuSeparator, SubMenu } from "../../ui/Menu";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { pickProject } from "../newthread/actions";
import { copyText, reportAsync, reveal } from "../shell/feedback";
import { isRenaming, openSettings, startRename } from "../shell/state";
import { finishWorkspaceRename, newChat, removeWorkspace } from "./actions";
import { OptionsMenu } from "./OptionsMenu";
import { SectionHeader } from "./SectionHeader";
import { ThreadRow } from "./ThreadRow";
import { childrenOf, passesFilter, sidebarView, sortThreads, visibleLimit, withChildren } from "./view";

const sectionOpen = signal(true);
const collapsed = signal<Set<string>>(new Set());
const expanded = signal<Set<string>>(new Set());

function toggled(current: Set<string>, id: string): Set<string> {
  const next = new Set(current);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  return next;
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
      <MenuItem icon="new-chat" label={t("nav.newChat")} disabled={source() === "pending"} onSelect={() => newChat(props.project.projectId)} testID="workspace-menu-new" />
      <MenuItem icon="external" label={t("settings.workspace.reveal")} onSelect={() => reveal(props.project.workspaceRoot)} testID="workspace-menu-reveal" />
      <MenuItem icon="copy" label={t("workspace.copyPath")} onSelect={() => copyText(props.project.workspaceRoot)} testID="workspace-menu-copy" />
      <MenuItem icon="rename" label={t("settings.workspace.rename")} disabled={!live()} onSelect={() => startRename(props.project.projectId, "row")} testID="workspace-menu-rename" />
      <SubMenu
        icon="agent"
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
      <MenuItem icon="settings" label={t("workspace.settings")} onSelect={() => openSettings("workspaces")} testID="workspace-menu-settings" />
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

function EmptyRow(props: { label: string; indent?: boolean }) {
  return (
    <View class="h-8 justify-center" classList={{ "pl-8 pr-2": props.indent === true, "px-2": props.indent !== true }}>
      <Txt tone="4" lines={1}>
        {props.label}
      </Txt>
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
      icon={open() ? "workspace-open" : "workspace"}
      hoverIcon={open() ? "chevron-down" : "chevron-right"}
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
            tooltip={<Tip label={t("sidebar.newChatIn", { name: props.project.name })} shortcut="mod+n" placement="top" />}
            disabled={source() === "pending"}
            onPress={() => newChat(id())}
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
        <If when={all().length > 0} else={<EmptyRow label={t("sidebar.noChats")} indent />}>
          <Each of={withChildren(shownRoots(), all())} key={(thread) => thread.threadId}>
            {(thread) => <ThreadRow thread={thread()} nested={thread().parentThreadId != null} subthreads={childrenOf(thread(), all())} />}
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
            <If when={source() === "live"}>
              <IconButton
                icon="workspace-add"
                size={24}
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
        <If when={projects().length > 0} else={<EmptyRow label={t("sidebar.noWorkspaces")} />}>
          <If when={sidebarView().grouping === "workspace"} else={<FlatList />}>
            <View class="gap-2">
              <Each of={projects()} key={(project) => project.projectId}>
                {(project) => <Workspace project={project()} />}
              </Each>
            </View>
          </If>
        </If>
      </If>
    </View>
  );
}
