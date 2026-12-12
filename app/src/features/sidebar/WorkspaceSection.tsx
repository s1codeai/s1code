import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { desktopText } from "../../i18n/locale";
import { toggled } from "../../lib/collections";
import {
  agentsIn,
  allThreads,
  allThreadsOf,
  isScratchThread,
  defaultEnvId,
  NO_WORKSPACE,
  scratchProjectIn,
  scratchProjects,
  settingsIn,
  source,
  workspaces,
  agentOf,
  environmentOf,
  isLive,
  isOnline,
  LOCAL,
  projectGroups,
  projectKey,
  threadKey,
} from "../../store/session";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { environmentName, shortPath } from "../../shared/names";
import { currentThread, preferredGroupProject } from "../../store/selection";
import { saveProjectAutoPull } from "../../store/settings";
import { setProjectAgent } from "../../store/threads";
import type { ProjectGroupView, ProjectView, ThreadView } from "../../store/types";
import { IconButton } from "../../ui/IconButton";
import { InlineInput } from "../../ui/InlineInput";
import { isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { ContextMenu, Menu, MenuIconTrigger, MenuItem, MenuNote, MenuSeparator, SubMenu } from "../../ui/Menu";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { glide, retain, Reveal } from "../../ui/motion";
import { openAddProject } from "../newthread/actions";
import { copyText, reportAsync, reveal } from "../../shared/feedback";
import { isRenaming, startRename } from "../../shared/rename";
import { openRepositorySettings } from "../settings/navigation";
import { finishWorkspaceRename, newChat, removeWorkspace } from "./actions";
import { OptionsMenu } from "./OptionsMenu";
import { SectionHeader } from "./SectionHeader";
import { ThreadRow } from "./ThreadRow";
import { childrenOf, listed, sidebarView, sortThreads, visibleLimit, withChildren } from "./view";
import { rowsMayMove } from "./shiftGuard";
import { shortcuts } from "../../shared/shortcuts";

const sectionOpen = signal(true);
const collapsed = signal<Set<string>>(new Set());
const groupToggle = signal<string | null>(null);
const expanded = signal<Set<string>>(new Set());

function ProjectAutoPullMenu(props: { project: ProjectView }) {
  const envSettings = () => settingsIn(props.project.envId);
  const override = () => envSettings().projectAutoPullOverrides.find(({ projectId }) => projectId === props.project.projectId)?.enabled;
  const label = (enabled: boolean) => enabled ? t("settings.autoPullOn") : t("settings.autoPullOff");
  const save = (enabled: boolean | null) => reportAsync(saveProjectAutoPull(props.project.projectId, enabled, props.project.envId));
  return (
    <SubMenu icon="pull" label={t("settings.autoPull")} value={label(override() ?? envSettings().defaultAutoPull)} testID="workspace-menu-auto-pull">
      <MenuItem checkable checked={override() === undefined} label={t("settings.autoPullDefault", { state: label(envSettings().defaultAutoPull) })}
        disabled={!isOnline(props.project.envId)} onSelect={() => void save(null)} testID="workspace-auto-pull-default" />
      <MenuItem checkable checked={override() === true} label={t("settings.autoPullOn")}
        disabled={!isOnline(props.project.envId)} onSelect={() => void save(true)} testID="workspace-auto-pull-on" />
      <MenuItem checkable checked={override() === false} label={t("settings.autoPullOff")}
        disabled={!isOnline(props.project.envId)} onSelect={() => void save(false)} testID="workspace-auto-pull-off" />
    </SubMenu>
  );
}

function NewChatItem(props: { project: ProjectView }) {
  return <MenuItem icon="new-chat" label={t("nav.newChat")} disabled={source() === "pending"} onSelect={() => newChat(props.project)} testID="workspace-menu-new" />;
}

function WorkspaceMenu(props: { project: ProjectView; inGroup?: boolean }) {
  const fallbackAgent = () => agentOf(settingsIn(props.project.envId).defaultAgentId, props.project.envId)?.name ?? "";
  const online = () => isOnline(props.project.envId);
  return (
    <>
      <If when={!props.inGroup}><NewChatItem project={props.project} /></If>
      <If when={props.project.envId === LOCAL}>
        <MenuItem icon="external" label={desktopText("settings.workspace.reveal")} onSelect={() => reveal(props.project.workspaceRoot)} testID="workspace-menu-reveal" />
      </If>
      <MenuItem icon="copy" label={t("workspace.copyPath")} onSelect={() => copyText(props.project.workspaceRoot)} testID="workspace-menu-copy" />
      <MenuItem icon="rename" label={t("settings.workspace.rename")} disabled={!online()} onSelect={() => startRename(projectKey(props.project), "row")} testID="workspace-menu-rename" />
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
          disabled={!online()}
          onSelect={() => reportAsync(setProjectAgent(props.project, ""))}
        />
        <Each of={agentsIn(props.project.envId).filter((agent) => agent.enabled)} key={(agent) => agent.agentId}>
          {(agent) => (
            <MenuItem
              checkable
              checked={props.project.defaultAgentId === agent().agentId}
              label={agent().name}
              disabled={!online()}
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
        disabled={!online()}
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

function Threads(props: { id: string; all: ThreadView[]; indent?: boolean; showMachine?: boolean }) {
  const roots = () => sortThreads(props.all.filter((thread) => !thread.parentThreadId));
  const shownRoots = () => {
    if (expanded().has(props.id)) return roots();
    const limit = visibleLimit();
    const current = currentThread();
    return roots().filter((thread, index) => index < limit || (
      thread.envId === current?.envId && thread.threadId === (current.parentThreadId ?? current.threadId)
    ));
  };
  const overflow = () => roots().length > visibleLimit();
  const kept = retain(() => withChildren(shownRoots(), props.all), threadKey);
  const flow = glide(() => kept().map((entry) => threadKey(entry.item)).join("\n"), undefined, "snap");
  return (
    <If when={kept().length > 0} else={<EmptyRow label={t("sidebar.noChats")} indent={props.indent} />}>
      <View ref={flow} class="w-full gap-1" onLayout={rowsMayMove}>
        <Each of={kept()} key={(entry) => threadKey(entry.item)}>
          {(entry) => (
            <ThreadRow
              thread={entry().item}
              leaving={entry().leaving}
              nested={entry().item.parentThreadId != null}
              subthreads={childrenOf(entry().item, props.all)}
              showMachine={props.showMachine}
              arriving={entry().arriving}
            />
          )}
        </Each>
      </View>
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

function MachineTag(props: { envId: string; chip?: boolean }) {
  const name = () => environmentName(environmentOf(props.envId), props.envId);
  return (
    <View
      testID={`workspace-env-${props.envId}`}
      class="max-w-[96px] flex-row items-center gap-1"
      classList={{ "min-w-0 flex-1 rounded-(--radius-row) bg-surface-2 px-1": props.chip === true }}
      tooltip={props.chip ? <Tip label={name()} /> : undefined}
    >
      <EnvIndicator envId={props.envId} />
      <Txt size="small" tone="3" lines={1} shrink>{name()}</Txt>
    </View>
  );
}

function GroupMenu(props: { group: ProjectGroupView }) {
  return (
    <If when={props.group.members.length > 1} else={<WorkspaceMenu project={props.group.representative} />}>
      <NewChatItem project={preferredGroupProject(props.group)} />
      <MenuItem icon="copy" label={t("workspace.copyPath")} onSelect={() => copyText(props.group.representative.workspaceRoot)} testID="workspace-menu-copy" />
      <MenuSeparator />
      <Each of={props.group.members} key={projectKey}>
        {(project) => (
          <SubMenu
            icon={project().envId === LOCAL ? "laptop" : "cloud"}
            label={environmentName(environmentOf(project().envId), project().envId)}
            value={project().name === props.group.name ? undefined : project().name}
          >
            <MenuNote text={shortPath(project().workspaceRoot)} />
            <WorkspaceMenu project={project()} inGroup />
          </SubMenu>
        )}
      </Each>
    </If>
  );
}

function GroupNewChat(props: { group: ProjectGroupView; id: string; onOpenChange: (open: boolean) => void }) {
  const label = () => t("sidebar.newChatIn", { name: props.group.name });
  const tip = () => <Tip label={t("nav.newChat")} detail={props.group.name} shortcut={props.group.targets.length === 1 ? shortcuts.newChat : undefined} placement="top" />;
  const preferred = () => preferredGroupProject(props.group);
  const choices = () => [preferred(), ...props.group.targets.filter((target) => target.envId !== preferred().envId)];
  return (
    <If when={props.group.targets.length > 1} else={
      <IconButton
        icon="plus"
        size={24}
        label={label()}
        tooltip={tip()}
        disabled={source() === "pending"}
        onPress={() => newChat(preferred())}
        testID={`workspace-new-${props.id}`}
      />
    }>
      <Menu label={label()} align="start" onOpenChange={props.onOpenChange} trigger={<MenuIconTrigger icon="plus" size={24} variant="row" tooltip={tip()} testID={`workspace-new-${props.id}`} />}>
        <MenuNote text={label()} />
        <Each of={choices()} key={(project) => project.envId}>
          {(project) => (
            <MenuItem
              testID={`workspace-new-on-${project().envId}`}
              leading={<EnvIndicator envId={project().envId} />}
              label={environmentName(environmentOf(project().envId), project().envId)}
              description={shortPath(project().workspaceRoot)}
              checkable
              checked={project().envId === preferred().envId}
              disabled={!isOnline(project().envId)}
              onSelect={() => newChat(project())}
            />
          )}
        </Each>
      </Menu>
    </If>
  );
}

function Workspace(props: { group: ProjectGroupView }) {
  const representative = () => props.group.representative;
  const id = () => props.group.members.length === 1 ? representative().projectId : props.group.key;
  const open = () => !collapsed().has(props.group.key);
  const all = () => listed(props.group.members.flatMap(allThreadsOf));
  const spansMachines = () => props.group.targets.length > 1;
  const menuOpen = signal(false);
  const editor = () => {
    const project = props.group.members.find((member) => isRenaming(projectKey(member), "row"));
    if (!project) return undefined;
    return (
      <InlineInput
        testID={`workspace-rename-${id()}`}
        value={project.name}
        label={t("settings.workspace.rename")}
        onDone={(value) => finishWorkspaceRename(project, value)}
      />
    );
  };
  const row = () => (
    <ListItem
      testID={`workspace-${id()}`}
      label={props.group.name}
      icon={open() ? "folder-open" : "folder"}
      hoverIcon={open() ? "chevron-down" : "chevron-right"}
      accessory={spansMachines() ? (
        <View
          class="min-w-0 flex-row items-center gap-1"
          classList={{ "max-w-[80px]": isNarrow(), "max-w-[116px] group-hover:max-w-[80px]": !isNarrow() }}
        >
          <Each of={props.group.targets} key={(project) => project.envId}>
            {(project) => <MachineTag envId={project().envId} chip />}
          </Each>
        </View>
      ) : undefined}
      trailing={spansMachines() || representative().envId === LOCAL ? undefined : <MachineTag envId={representative().envId} />}
      actionsPinned={menuOpen()}
      editor={editor()}
      actions={
        <>
          <Menu
            label={t("settings.workspace.more")}
            align="start"
            width="narrow"
            onOpenChange={(open) => menuOpen.set(open)}
            trigger={<MenuIconTrigger icon="more" size={24} variant="row" testID={`workspace-more-menu-${id()}`} />}
          >
            <GroupMenu group={props.group} />
          </Menu>
          <GroupNewChat group={props.group} id={id()} onOpenChange={(open) => menuOpen.set(open)} />
        </>
      }
      onPress={() => {
        groupToggle.set(props.group.key);
        collapsed.update((current) => toggled(current, props.group.key));
      }}
    />
  );
  return (
    <View class="w-full" onLayout={rowsMayMove}>
      <If when={!isNarrow()} else={row()}>
        <ContextMenu trigger={row()}>
          <GroupMenu group={props.group} />
        </ContextMenu>
      </If>
      <Reveal
        open={open()}
        animate={groupToggle() === props.group.key}
        class="-mx-1"
        content={<View class="w-full gap-1 px-1 pt-1"><Threads id={props.group.key} all={all()} showMachine={spansMachines()} indent /></View>}
      />
    </View>
  );
}

const chatsOpen = signal(true);

export function ChatsSection() {
  const scratch = () => scratchProjectIn(defaultEnvId());
  const all = () => listed(scratchProjects().flatMap(allThreadsOf));
  return (
    <If when={all().length > 0}>
      <View testID="chats-section" onLayout={rowsMayMove}>
        <SectionHeader
          label={t("sidebar.chats")}
          open={chatsOpen()}
          testID="chats-toggle"
          onToggle={() => chatsOpen.set(!chatsOpen())}
          trailing={workspaces().length > 0 ? (
            <IconButton
              icon="plus"
              size={24}
              label={t("nav.newChat")}
              tooltip={<Tip label={t("nav.newChat")} placement="top" />}
              disabled={source() === "pending"}
              onPress={() => newChat({ envId: defaultEnvId(), projectId: scratch()?.projectId ?? NO_WORKSPACE })}
              testID="chats-new"
            />
          ) : undefined}
        />
        <Reveal open={chatsOpen()} animate class="-mx-1" content={<View class="w-full gap-1 px-1 pt-1"><Threads id={NO_WORKSPACE} all={all()} /></View>} />
      </View>
    </If>
  );
}

function FlatList() {
  const all = () => listed(allThreads().filter((thread) => !isScratchThread(thread)));
  const roots = () => sortThreads(all().filter((thread) => !thread.parentThreadId));
  const kept = retain(() => withChildren(roots(), all()), threadKey);
  const flow = glide(() => kept().map((entry) => threadKey(entry.item)).join("\n"), undefined, "snap");
  return (
    <If when={kept().length > 0} else={<EmptyRow label={t("sidebar.noChats")} />}>
      <View ref={flow} class="w-full gap-1" onLayout={rowsMayMove}>
        <Each of={kept()} key={(entry) => threadKey(entry.item)}>
          {(entry) => (
            <ThreadRow
              thread={entry().item}
              leaving={entry().leaving}
              nested={entry().item.parentThreadId != null}
              subthreads={childrenOf(entry().item, all())}
              arriving={entry().arriving}
            />
          )}
        </Each>
      </View>
    </If>
  );
}

export function WorkspaceSection() {
  const groupsFlow = glide(() => projectGroups().map((group) => group.key).join("\n"), undefined, "snap");
  return (
    <View onLayout={rowsMayMove}>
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
      <Reveal open={sectionOpen()} animate class="-mx-1" content={<View class="w-full gap-1 px-1 pt-1">
        <If when={workspaces().length > 0} else={
          <View class="gap-1">
            <EmptyRow label={t("sidebar.noWorkspaces")} />
            <If when={isLive()}>
              <ListItem testID="empty-add-project" icon="workspace-add" label={t("new.addProject")} onPress={openAddProject} />
            </If>
          </View>
        }>
          <If when={sidebarView().grouping === "workspace"} else={<FlatList />}>
            <View ref={groupsFlow} class="gap-2">
              <Each of={projectGroups()} key={(group) => group.key}>
                {(group) => <Workspace group={group()} />}
              </Each>
            </View>
          </If>
        </If>
      </View>} />
    </View>
  );
}
