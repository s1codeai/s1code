import { computed, signal, View, type JSX, type Motion } from "nsh";
import { t } from "nsh/i18n";
import { desktopText } from "../../i18n/locale";
import { groupBy, toggled } from "../../lib/collections";
import { watch } from "../../lib/reactive";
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
  hasPermission,
  isLive,
  isOnline,
  LOCAL,
  parentOf,
  projectGroups,
  projectGroup,
  projectKey,
  remoteEnvironments,
  threadKey,
} from "../../store/session";
import { connectionState } from "../../shared/connection";
import { environmentName, groupMachines, machineName, shortPath } from "../../shared/names";
import { currentThread, preferredGroupProject } from "../../store/selection";
import { launchOrigin, unlistedLaunches, type Launch, type LaunchChoice } from "../../store/launches";
import { saveProjectAutoPull } from "../../store/settings";
import type { NewDraft } from "../../store/newDrafts";
import { setProjectAgent } from "../../store/threads";
import type { ProjectCloneView, ProjectGroupView, ProjectView, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { ControlRow } from "../../ui/ControlRow";
import { Glyph } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { InlineInput } from "../../ui/InlineInput";
import { isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { ContextMenu, Menu, MenuIconTrigger, MenuItem, MenuNote, MenuSeparator, SubMenu } from "../../ui/Menu";
import { HintText, HoverCard, Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { VirtualRows } from "../../ui/VirtualRows";
import { glide, rowMotion, Spinner } from "../../ui/motion";
import { setDrawerOpen } from "../../shared/dialogs";
import { openAddMachine } from "../environments/actions";
import { environmentStatus } from "../environments/presentation";
import { addProjectIn, openAddProject } from "../newthread/actions";
import { listedDrafts } from "../newthread/drafts";
import { copyText, reportAsync, reveal } from "../../shared/feedback";
import { endRename, isRenaming, startRename } from "../../shared/rename";
import { openMachine, openProjectSettings } from "../settings/navigation";
import { finishWorkspaceRename, newChat, removeWorkspace } from "./actions";
import { DraftRow } from "./DraftRow";
import { LaunchRow } from "./LaunchRow";
import { OptionsMenu } from "./OptionsMenu";
import { MAX_ANIMATED_ROWS, SectionBody, SectionHeader, threadRows, type ThreadEntry } from "./SectionHeader";
import { EdgeSlot, RemoteMark, ThreadRow } from "./ThreadRow";
import { childrenByParent, collapsedFolders, isDraft, isFolded, isLaunch, keepOrderWhileRenaming, listed, previewThreads, PROJECT_PREVIEW_COUNT, remoteChildren, rowKey, rowsShown, rowState, sidebarView, sortRoots, workstreamPlace, type ListRow, type PreviewStep, type ThreadPreview } from "./view";
import { dismissRowCard, forgetRowCard, requestRowCard, rowCardOpen } from "./rowCard";
import { rowsMayMove } from "./shiftGuard";
import { shortcuts } from "../../shared/shortcuts";
import { activeSideChat } from "../../shared/panes";
import { crewState } from "../workbench/crew";
import { canCreateIn, openNewWorkstream } from "../workstream/actions";
import { staysListed } from "../workstream/groups";

const sectionOpen = signal(true);
const chatsOpen = signal(true);
const previewSteps = signal<Readonly<Record<string, PreviewStep>>>({});

const isFoldedAway = (place: string) => place === NO_WORKSPACE
  ? !chatsOpen()
  : !sectionOpen() || (sidebarView().grouping === "workspace" && collapsedFolders().has(place));

type Unsent = Launch | NewDraft;

const choicePlace = ({ envId, projectId }: LaunchChoice) => projectId === null
  ? NO_WORKSPACE
  : projectGroup({ envId, projectId })?.key ?? null;

function unsentPlace(row: Unsent): string | null {
  const place = choicePlace(row.choice);
  return place !== null && isLaunch(row) && row.problem && isFoldedAway(place) ? null : place;
}

const unsent = computed<Unsent[]>(() => {
  const drafts = sidebarView().hidden.includes("draft") ? [] : listedDrafts();
  return [...drafts.filter(({ choice }) => choicePlace(choice) !== null || isOnline(choice.envId)), ...unlistedLaunches()];
});
const unsentByPlace = computed(() => groupBy(unsent(), unsentPlace));
const unsentAt = (place: string | null) => unsentByPlace().get(place) ?? [];
export const strayUnsent = computed(() => unsentAt(null));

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

function NewProjectItem(props: { project: ProjectView }) {
  return (
    <If when={isOnline(props.project.envId) && canCreateIn(props.project.envId)}>
      <MenuItem icon="project" label={t("workstream.new")} testID="workspace-menu-new-project"
        onSelect={() => { setDrawerOpen(false); openNewWorkstream({ envId: props.project.envId, projectId: props.project.projectId }); }} />
    </If>
  );
}

function NewChatItem(props: { project: ProjectView }) {
  return (
    <MenuItem icon="new-chat" label={t("nav.newChat")} disabled={source() === "pending" || !hasPermission(props.project.envId, "operate")}
      onSelect={() => newChat(props.project)} testID="workspace-menu-new" />
  );
}

function WorkspaceMenu(props: { project: ProjectView }) {
  const fallbackAgent = () => agentOf(settingsIn(props.project.envId).defaultAgentId, props.project.envId)?.name ?? "";
  const online = () => isOnline(props.project.envId);
  return (
    <>
      <NewChatItem project={props.project} />
      <NewProjectItem project={props.project} />
      <If when={props.project.envId === LOCAL}>
        <MenuItem icon="external" label={desktopText("settings.workspace.reveal")} onSelect={() => reveal(props.project.workspaceRoot)} testID="workspace-menu-reveal" />
      </If>
      <MenuItem icon="copy" label={t("workspace.copyPath")} onSelect={() => copyText(props.project.workspaceRoot, "path")} testID="workspace-menu-copy" />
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
      <MenuItem icon="settings" label={t("settings.project.settings")} onSelect={() => openProjectSettings(props.project.envId, props.project.projectId)} testID="workspace-menu-settings" />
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
    <View class="h-7 justify-center" classList={{ "pl-9 pr-2": props.indent === true, "px-2": props.indent !== true }}>
      <Txt size="nav" tone="4" lines={1}>
        {props.label}
      </Txt>
    </View>
  );
}

function Child(props: { entry: ThreadEntry<ThreadView>; arriving: boolean; grouped?: boolean }) {
  const motion = rowMotion(() => props.entry.arriving || props.arriving);
  return <ThreadRow thread={props.entry.item} nested grouped={props.grouped} motion={motion} />;
}

function Family(props: { root: ThreadView; motion: Motion; arriving: boolean; subthreads: ThreadView[]; grouped?: boolean }) {
  const { rows, flow } = threadRows(keepOrderWhileRenaming(() => props.subthreads), threadKey);
  return (
    <View ref={flow} class="w-full" onLayout={rowsMayMove}>
      <ThreadRow thread={props.root} motion={props.motion} subthreads={props.subthreads} grouped={props.grouped} />
      <If when={rows().length > 0}>
        <SectionBody open={!isFolded(props.root)} count={rows().length}>
          <VirtualRows each={rows()} keyExtractor={(child) => threadKey(child.item)} estimatedItemSize={isNarrow() ? 44 : 28} contentClass="gap-0.5">
            {(child) => <Child entry={child()} arriving={props.arriving} grouped={props.grouped} />}
          </VirtualRows>
        </SectionBody>
      </If>
    </View>
  );
}

export function UnsentRow(props: { row: ListRow; motion?: Motion; grouped?: boolean }) {
  return (
    <>
      <If when={isDraft(props.row) ? props.row : undefined}>
        {(draft) => <DraftRow draft={draft()} motion={props.motion} grouped={props.grouped} />}
      </If>
      <If when={isLaunch(props.row) ? props.row : undefined}>
        {(launch) => <LaunchRow launch={launch()} motion={props.motion} grouped={props.grouped} />}
      </If>
    </>
  );
}

function listedChildren(root: ThreadView, children: ThreadView[]): ThreadView[] {
  if (!root.workstream) return children;
  const shown = activeSideChat();
  return children.filter((child) => rowState(child) === "attention" || staysListed(child, crewState(child, false))
    || (shown?.threadId === child.threadId && shown.envId === child.envId));
}

function Row(props: { entry: ThreadEntry<ListRow>; families: Map<string, ThreadView[]>; grouped?: boolean }) {
  const motion = rowMotion(() => props.entry.arriving);
  const root = () => (isLaunch(props.entry.item) || isDraft(props.entry.item) ? undefined : props.entry.item);
  return (
    <>
      <UnsentRow row={props.entry.item} motion={motion} grouped={props.grouped} />
      <If when={root()}>
        {(root) => (
          <Family root={root()} motion={motion} arriving={props.entry.arriving}
            subthreads={listedChildren(root(), props.families.get(threadKey(root())) ?? [])} grouped={props.grouped} />
        )}
      </If>
    </>
  );
}

export function Rows(props: { roots: ListRow[]; all: ThreadView[]; grouped?: boolean; bulkToggle?: boolean; empty?: JSX.Element; children?: JSX.Element }) {
  const { rows, flow } = threadRows(() => props.roots, rowKey, () => props.bulkToggle === true);
  const families = computed(() => childrenByParent([...props.all, ...remoteChildren()]));
  return (
    <If when={rows().length > 0} else={props.empty}>
      <View ref={flow} class="-m-0.5 gap-0.5 overflow-hidden p-0.5" onLayout={rowsMayMove}>
        <VirtualRows each={rows()} keyExtractor={(entry) => rowKey(entry.item)} estimatedItemSize={isNarrow() ? 44 : 28} contentClass="gap-0.5">
          {(entry) => <Row entry={entry()} families={families()} grouped={props.grouped} />}
        </VirtualRows>
      </View>
      {props.children}
    </If>
  );
}

function rootsBeside(above: Unsent[], all: ThreadView[]) {
  const launches = new Set(above.filter(isLaunch).map(row => row.id));
  return all.filter(thread => {
    if (parentOf(thread) || (thread.workstream && workstreamPlace() === "section")) return false;
    const origin = launches.size ? launchOrigin(thread) : undefined;
    return !origin || !launches.has(origin);
  });
}

const previewOf = (id: string, above: Unsent[], roots: ThreadView[]) =>
  previewThreads(roots, previewSteps()[id] ?? "preview", currentThread, above.filter(isLaunch).length);

const shownCount = (id: string, above: Unsent[], all: ThreadView[]) => {
  const { projects, chats } = sortRoots(rootsBeside(above, all));
  return above.length + rowsShown([...projects, ...previewOf(id, above, chats).shown], () => childrenByParent([...all, ...remoteChildren()]));
};

const chatCount = (above: Unsent[], all: ThreadView[]) => above.length + rootsBeside(above, all).length;

function previewLabel(preview: ThreadPreview): string {
  if (preview.next === "preview") return t("sidebar.less");
  return preview.step === "preview" ? t("sidebar.showMore", { count: preview.hidden }) : t("sidebar.showAll", { count: preview.hidden });
}

function Threads(props: { id: string; all: ThreadView[]; above: Unsent[]; indent?: boolean; grouped?: boolean }) {
  const sorted = computed(() => sortRoots(rootsBeside(props.above, props.all)));
  const projects = keepOrderWhileRenaming(() => sorted().projects, () => props.all);
  const roots = keepOrderWhileRenaming(() => sorted().chats, () => props.all);
  const preview = computed(() => previewOf(props.id, props.above, roots()));
  const extended = computed(() => preview().step === "more");
  const go = (step: PreviewStep) => previewSteps.update(({ [props.id]: _, ...rest }) => (step === "preview" ? rest : { ...rest, [props.id]: step }));
  return (
    <Rows roots={[...projects(), ...props.above, ...preview().shown]} all={props.all} bulkToggle={preview().step === "all" && roots().length - PROJECT_PREVIEW_COUNT > MAX_ANIMATED_ROWS}
      grouped={props.grouped} empty={<EmptyRow label={t("sidebar.noChats")} indent={props.indent} />}>
      <If when={preview().next}>
        {(next) => (
          <ListItem
            testID={`workspace-more-${props.id}`}
            label={previewLabel(preview())}
            indent
            dense
            tone="3"
            trailing={extended() ? (
              <ControlRow height={24} place="end">
                <Button label={t("sidebar.less")} testID={`workspace-less-${props.id}`} onPress={() => go("preview")} />
              </ControlRow>
            ) : undefined}
            onPress={() => go(next())}
          />
        )}
      </If>
    </Rows>
  );
}

function GroupMenu(props: { group: ProjectGroupView }) {
  return (
    <If when={props.group.members.length > 1} else={<WorkspaceMenu project={props.group.representative} />}>
      <NewChatItem project={preferredGroupProject(props.group)} />
      <NewProjectItem project={preferredGroupProject(props.group)} />
      <MenuSeparator />
      <Each of={props.group.members} key={projectKey}>
        {(project) => (
          <SubMenu
            icon={project().envId === LOCAL ? "laptop" : "cloud"}
            testID={`workspace-menu-at-${project().envId}`}
            label={machineName(environmentOf(project().envId))}
            value={project().name === props.group.name ? undefined : project().name}
          >
            <MenuNote text={shortPath(project().workspaceRoot)} />
            <WorkspaceMenu project={project()} />
          </SubMenu>
        )}
      </Each>
    </If>
  );
}

function GroupNewChat(props: { group: ProjectGroupView; id: string; onOpenChange: (open: boolean) => void }) {
  const label = () => t("sidebar.newIn", { name: props.group.name });
  const tip = () => <Tip label={label()} shortcut={shortcuts.newChat} placement="top" />;
  const preferred = () => preferredGroupProject(props.group);
  const creatable = () => isOnline(preferred().envId) && canCreateIn(preferred().envId);
  return (
    <If when={creatable()} else={
      <IconButton icon="plus" label={label()} tooltip={tip()} disabled={source() === "pending" || !hasPermission(preferred().envId, "operate")}
        onPress={() => newChat(preferred())} testID={`workspace-new-${props.id}`} />
    }>
      <Menu label={label()} align="start" onOpenChange={props.onOpenChange} trigger={<MenuIconTrigger icon="plus" variant="row" tooltip={tip()} testID={`workspace-new-${props.id}`} />}>
        <NewChatItem project={preferred()} />
        <NewProjectItem project={preferred()} />
      </Menu>
    </If>
  );
}

const cloneMarks: Record<ProjectCloneView["phase"], ((id: string, name: string) => JSX.Element) | null> = {
  running: (id, name) => <Spinner size={16} label={t("clone.running", { name })} testID={`workspace-cloning-${id}`} />,
  failed: (id) => <Icon name="alert-circle" size={16} tone="destructive" testID={`workspace-clone-failed-${id}`} />,
  done: null,
  cancelled: null,
};

function Workspace(props: { group: ProjectGroupView }) {
  const representative = () => props.group.representative;
  const id = () => props.group.members.length === 1 ? representative().projectId : props.group.key;
  const open = () => !collapsedFolders().has(props.group.key);
  const all = computed(() => groupThreads(props.group));
  const above = computed(() => unsentAt(props.group.key));
  const remote = () => props.group.targets.some((project) => project.envId !== LOCAL);
  const location = () => props.group.targets.length > 1 ? groupMachines(props.group) : [groupMachines(props.group), shortPath(representative().workspaceRoot)].join(" · ");
  const mixed = () => remote() && props.group.targets.some((project) => project.envId === LOCAL);
  const away = computed(() => remote() && !mixed());
  const marked = computed(() => away() && !isNarrow());
  const mark = () => (away() ? <RemoteMark envIds={props.group.targets.map((project) => project.envId)} testID={`workspace-env-${id()}`} /> : undefined);
  const clone = () => props.group.members.map((member) => member.cloneStatus?.phase).find((phase) => phase && cloneMarks[phase]);
  const rowIcon = () => {
    if (clone()) return undefined;
    return open() ? "folder-open" : "folder";
  };
  const menuOpen = signal(false);
  const contextOpen = signal(false);
  const cardKey = () => `workspace:${id()}`;
  const cardOpen = () => rowCardOpen(cardKey());
  watch(cardKey, (key) => () => forgetRowCard(key));
  const renamed = () => props.group.members.find((member) => isRenaming(projectKey(member), "row"));
  const renaming = computed(() => renamed() !== undefined);
  const row = () => (
    <ListItem
      testID={`workspace-${id()}`}
      label={props.group.name}
      foldedCount={chatCount(above(), all())}
      dense
      icon={rowIcon()}
      leading={clone() ? cloneMarks[clone() ?? "done"]?.(id(), props.group.name) : undefined}
      hoverChevronOpen={open()}
      accessory={isNarrow() ? mark() : undefined}
      trailing={marked() ? <EdgeSlot>{mark()}</EdgeSlot> : undefined}
      actionsPinned={menuOpen()}
      editor={renaming() ? (
        <InlineInput testID={`workspace-rename-${id()}`} value={renamed()?.name ?? ""} label={t("settings.workspace.rename")}
          onDone={(value) => {
            const project = renamed();
            if (project) finishWorkspaceRename(project, value);
            else endRename();
          }} />
      ) : undefined}
      actions={
        <>
          <Menu
            label={t("settings.workspace.more")}
            align="start"
            onOpenChange={(open) => menuOpen.set(open)}
            trigger={<MenuIconTrigger icon="more" variant="row" testID={`workspace-more-menu-${id()}`} />}
          >
            <GroupMenu group={props.group} />
          </Menu>
          <GroupNewChat group={props.group} id={id()} onOpenChange={(open) => menuOpen.set(open)} />
        </>
      }
      onPress={() => {
        dismissRowCard();
        collapsedFolders.update((current) => toggled(current, props.group.key));
      }}
    />
  );
  return (
    <View class="w-full" onLayout={rowsMayMove}>
      <If when={!isNarrow()} else={row()}>
        <ContextMenu
          onOpenChange={(open) => {
            contextOpen.set(open);
            if (open) dismissRowCard();
          }}
          trigger={
            <If when={remote()} else={row()}>
              <HoverCard
                content={() => <HintText label={props.group.name} detail={location()} />}
                open={cardOpen() && !menuOpen() && !contextOpen()}
                onOpenChange={(open) => requestRowCard(cardKey(), open)}
                onYield={() => forgetRowCard(cardKey())}
                trigger={row()}
              />
            </If>
          }
        >
          <GroupMenu group={props.group} />
        </ContextMenu>
      </If>
      <SectionBody open={open()} count={shownCount(props.group.key, above(), all())} spaceAfter>
        <Threads id={props.group.key} all={all()} above={above()} grouped={!mixed()} indent />
      </SectionBody>
    </View>
  );
}

export function ChatsSection() {
  const scratch = () => scratchProjectIn(defaultEnvId());
  const all = computed(() => listed(scratchProjects().flatMap(allThreadsOf)));
  const above = computed(() => unsentAt(NO_WORKSPACE));
  const besideWorkspaces = computed(() => workspaces().length > 0);
  return (
    <If when={all().length + above().length > 0}>
      <View testID="chats-section" onLayout={rowsMayMove}>
        <SectionHeader
          label={t("sidebar.chats")}
          open={chatsOpen()}
          count={chatCount(above(), all())}
          testID="chats-toggle"
          onToggle={() => chatsOpen.set(!chatsOpen())}
          trailing={besideWorkspaces() ? (
            <IconButton
              icon="plus"
              label={t("nav.newChat")}
              tooltip={<Tip label={t("nav.newChat")} placement="top" />}
              disabled={source() === "pending"}
              onPress={() => newChat({ envId: defaultEnvId(), projectId: scratch()?.projectId ?? NO_WORKSPACE })}
              testID="chats-new"
            />
          ) : undefined}
        />
        <SectionBody open={chatsOpen()} count={shownCount(NO_WORKSPACE, above(), all())}>
          <Threads id={NO_WORKSPACE} all={all()} above={above()} />
        </SectionBody>
      </View>
    </If>
  );
}

const flatAll = computed(() => listed(allThreads().filter((thread) => !isScratchThread(thread))));
const flatAbove = computed(() => projectGroups().flatMap((group) => unsentAt(group.key)));

function FlatList() {
  const sorted = computed(() => sortRoots(rootsBeside(flatAbove(), flatAll())));
  const projects = keepOrderWhileRenaming(() => sorted().projects, flatAll);
  const roots = keepOrderWhileRenaming(() => sorted().chats, flatAll);
  return <Rows roots={[...projects(), ...flatAbove(), ...roots()]} all={flatAll()} empty={<EmptyRow label={t("sidebar.noChats")} />} />;
}

const projectsOpen = signal(true);

export function ProjectSection() {
  const all = computed(() => listed(allThreads()));
  const roots = keepOrderWhileRenaming(() => sortRoots(all().filter((thread) => !thread.parentThreadId)).projects, all);
  const filled = computed(() => roots().length > 0);
  const create = () => { setDrawerOpen(false); openNewWorkstream(); };
  return (
    <View testID="projects-section" onLayout={rowsMayMove}>
      <SectionHeader label={t("workstream.title")} open={projectsOpen()} count={roots().length} testID="projects-toggle" onToggle={() => projectsOpen.set(!projectsOpen())}
        trailing={filled() ? (
          <IconButton icon="plus" label={t("workstream.new")} tooltip={<Tip label={t("workstream.new")} placement="top" />} disabled={!isLive()} testID="projects-new" onPress={create} />
        ) : undefined} />
      <SectionBody open={projectsOpen()} count={all().length}>
        <Rows roots={roots()} all={all()} empty={<ListItem testID="projects-empty-new" icon="plus" label={t("workstream.new")} dense tone="3" disabled={!isLive()} onPress={create} />} />
      </SectionBody>
    </View>
  );
}

const groupThreads = (group: ProjectGroupView) => listed(group.members.flatMap(allThreadsOf));

function workspaceRows(): number {
  if (sidebarView().grouping !== "workspace") return flatAbove().length + rowsShown(rootsBeside(flatAbove(), flatAll()), () => childrenByParent(flatAll()));
  return projectGroups().reduce((count, group) =>
    count + 1 + (collapsedFolders().has(group.key) ? 0 : shownCount(group.key, unsentAt(group.key), groupThreads(group))), 0);
}

function EmptyWorkspaces() {
  return (
    <View class="gap-0.5">
      <EmptyRow label={t("sidebar.noWorkspaces")} />
      <Each of={remoteEnvironments()} key={(env) => env.envId}>
        {(env) => {
          const id = () => env().envId;
          const name = () => environmentName(env());
          return <ListItem testID={`empty-machine-${id()}`} label={name()} icon="cloud"
            description={<View class="min-w-0 flex-row items-center gap-1">
              <Glyph kind={environmentStatus(env()).glyph} />
              <Txt size="small" tone="3" lines={1} shrink>{connectionState(env())}</Txt>
            </View>}
            onPress={() => { setDrawerOpen(false); openMachine(id()); }}
            actionsPinned
            actions={<If when={hasPermission(id(), "operate")}>
              <IconButton icon="workspace-add" label={t("new.addProjectOn", { name: name() })} tip
                testID={`empty-remote-project-${id()}`} onPress={() => { setDrawerOpen(false); addProjectIn(id()); }} />
            </If>}
          />;
        }}
      </Each>
      <If when={isLive()}>
        <ListItem testID="empty-add-project" icon="workspace-add" label={t("new.addProject")} onPress={() => openAddProject()} />
        <ListItem testID="empty-add-machine" icon="cloud" label={t("machines.add")}
          onPress={() => { setDrawerOpen(false); openAddMachine(); }} />
      </If>
    </View>
  );
}

export function WorkspaceSection() {
  const groupsFlow = glide(() => projectGroups().map((group) => group.key).join("\n"), undefined, 140);
  return (
    <View onLayout={rowsMayMove}>
      <SectionHeader
        label={t("sidebar.workspaces")}
        open={sectionOpen()}
        count={sidebarView().grouping === "workspace" ? projectGroups().length : chatCount(flatAbove(), flatAll())}
        testID="workspaces-toggle"
        onToggle={() => sectionOpen.set(!sectionOpen())}
        trailing={
          <>
            <OptionsMenu />
            <If when={isLive()}>
              <IconButton
                icon="workspace-add"
                label={t("new.addProject")}
                tooltip={<Tip label={t("new.addProject")} placement="top" />}
                onPress={() => openAddProject()}
                testID="nav-add-project"
              />
            </If>
          </>
        }
      />
      <SectionBody open={sectionOpen()} count={workspaceRows()}>
        <If when={workspaces().length > 0} else={<EmptyWorkspaces />}>
          <If when={sidebarView().grouping === "workspace"} else={<FlatList />}>
            <View ref={groupsFlow} class="gap-0.5">
              <VirtualRows each={projectGroups()} keyExtractor={(group) => group.key} estimatedItemSize={isNarrow() ? 100 : 68} contentClass="gap-0.5">
                {(group) => <Workspace group={group()} />}
              </VirtualRows>
            </View>
          </If>
        </If>
      </SectionBody>
    </View>
  );
}
