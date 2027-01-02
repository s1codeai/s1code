import { nativeBrowser } from "../../store/browser";
import { updateAction } from "../updates/actions";
import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge } from "../../i18n/format";
import { detailsOpen, toggleDetails, toolsOffered } from "../workbench/tools";
import { openWorktreeSettings } from "../environments/target";
import { openSettings, openUsageSettings, searchOpen, setSearchOpen, setSettingsOpen } from "../../shared/dialogs";
import { hasWorkbench, openWorkbench, toggleWorkbenchMaximized } from "../../shared/panes";
import { shortcuts } from "../../shared/shortcuts";
import { currentThread, currentThreadId, isComposingNew, newThreadProject, preferredGroupProject, startNewThread, startNewThreadHere } from "../../store/selection";
import { LOCAL, agentsIn, environmentOf, environments, gitWorktreeOf, hasPermission, isLive, isScratch, projectGroups, projectOf, source, threadKey, threads } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { CommandPalette, type CommandItem } from "../../ui/CommandPalette";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Kbd } from "../../ui/Kbd";
import { Txt } from "../../ui/Txt";
import { openAddProject } from "../newthread/actions";
import { openNewWorkstream } from "../workstream/actions";
import { projectOfThread } from "../workstream/openItem";
import { startTask } from "../workstream/taskView";
import { supportsProjectTasks } from "../../store/workstreams";
import { openAddMachine } from "../environments/actions";
import { addMachineEntry } from "../environments/MachinesSection";
import { localEnvironmentAvailable, localEnvironmentEntry } from "../environments/LocalEnvironment";
import { canOpenPullRequestThread, openPullRequestThread } from "../newthread/PullRequestThreadDialog";
import { draftGitTarget } from "../newthread/git";
import { annotateCurrent, openRecentBrowser } from "../workbench/browser/state";
import { activeWorkbenchPane } from "../../shared/panes";
import { openProviderSettings } from "../settings/providers/selection";
import { browserSettingsPage, browserSettingsRows } from "../settings/pages/Browser";
import { diffSettingsPage, diffSettingsRows } from "../settings/pages/Diffs";
import { gitRows, gitSettingsPage } from "../settings/pages/Git";
import { accountName } from "../settings/providers/accounts";
import { worktreeGitRows } from "../settings/pages/Worktrees";
import { openForgePage } from "../shell/navigation";
import { openGitSettings, openProjectSettings, openSetting, openSettingEntry } from "../settings/navigation";
import type { SettingsPage } from "../../shared/dialogs";
import type { SettingEntry } from "../settings/rows";
import { failureText } from "../../shared/failures";
import { report } from "../../shared/feedback";
import { finishedChats, threadFailure } from "../sidebar/view";
import { agentName, environmentName, machineName, threadTitle, workspaceName } from "../../shared/names";
import { machineKeywords } from "../../shared/machineSearch";
import { checkoutTargets } from "../newthread/ProjectMachines";
import { revealThread } from "../shell/navigation";
import { chatSide, toggleSide } from "../shell/side";
import { canMove, showMove, offersMove } from "../thread/move";
import { canMoveToWorktree, hasLocalCheckout, moveThreadToWorktree } from "../sidebar/worktree";
import { launch, launcherBlocked, launcherEntries } from "../workbench/actions";
import { compactReady, compactSupported, compactThread } from "../workbench/compact";
import { showPullRequests } from "../thread/PullRequests";
import { showIssues } from "../thread/Issues";
import { canOpenBranchPicker, openBranchPicker } from "../workbench/BranchPicker";
import { initializeGit, summaryOf, threadGitInitTarget, type GitInitTarget } from "../workbench/git";

type PaletteCommand = CommandItem & { icon: IconName; thread?: ThreadView; machine?: string; run: () => void };

const query = signal("");
const hasQuery = computed(() => Boolean(query().trim()));

export function openSearch(initial = "") {
  query.set(initial);
  setSearchOpen(true);
}

export function toggleSearch() {
  if (searchOpen()) setSearchOpen(false);
  else openSearch();
}

function chatCommands(cache: WeakMap<ThreadView, PaletteCommand>, items: ThreadView[], group: string): PaletteCommand[] {
  const commands: PaletteCommand[] = [];
  for (const thread of items) {
    if (thread.handoff?.phase === "moved") continue;
    const label = threadTitle(thread);
    const agent = agentName(thread.agentId, thread.envId);
    const workspace = workspaceName(projectOf(thread));
    const machine = thread.envId === LOCAL ? undefined : environmentName(environmentOf(thread.envId), thread.envId);
    const previous = cache.get(thread);
    if (previous?.group === group && previous.label === label && previous.machine === machine &&
      previous.keywords?.[0] === agent && previous.keywords[1] === workspace) {
      commands.push(previous);
      continue;
    }
    const command: PaletteCommand = {
      id: `thread:${threadKey(thread)}`,
      label, group, icon: "chat", thread, machine,
      keywords: [
        agent, workspace, ...(machine ? machineKeywords(machine) : []),
        ...thread.pullRequests.flatMap((pr) => [pr.repository, `#${pr.number}`, `${pr.repository}#${pr.number}`, pr.url]),
        ...thread.issues.flatMap((issue) => [issue.key.scope, issue.displayKey, `${issue.key.scope}${issue.displayKey}`, issue.url]),
      ],
      run: () => revealThread(thread),
    };
    cache.set(thread, command);
    commands.push(command);
  }
  return commands;
}

function workspaceCommands(): PaletteCommand[] {
  return projectGroups().flatMap((group) => checkoutTargets(preferredGroupProject(group)).map((project): PaletteCommand => {
    const host = environmentOf(project.envId);
    const name = machineName(host);
    return {
      id: `workspace:${group.key}:${project.envId}`,
      label: project.envId === LOCAL && group.targets.length === 1
        ? t("sidebar.newChatIn", { name: group.name })
        : t("sidebar.newChatInOn", { name: group.name, env: name }),
      keywords: [
        ...machineKeywords(name), ...machineKeywords(host?.advertisedLabel ?? ""),
        ...group.members.flatMap((member) => member.envId === project.envId ? [member.name, member.workspaceRoot] : []),
      ],
      group: t("search.workspaces"),
      disabled: source() === "pending" || !hasPermission(project.envId, "operate"),
      icon: "folder",
      run: () => startNewThread(project),
    };
  }));
}

function providerCommands(): PaletteCommand[] {
  return environments().flatMap((env) => agentsIn(env.envId).map((agent) => ({
    id: `provider:${env.envId}/${agent.agentId}`,
    label: env.envId === LOCAL ? accountName(agent) : t("search.providerOn", { name: accountName(agent), env: environmentName(env) }),
    keywords: [agent.name, agent.agentId, agent.kind, t("settings.page.agents")],
    group: t("settings.page.agents"),
    icon: "agent",
    run: () => openProviderSettings({ envId: env.envId, agentId: agent.agentId }),
  })));
}

function worktreeCommands(active: ThreadView | undefined): PaletteCommand[] {
  const group = t("search.gitCommands");
  const manage: PaletteCommand = {
    id: "action:worktree-settings",
    label: t("worktree.openManagement"),
    keywords: ["worktree"],
    group,
    icon: "branch",
    run() {
      const thread = currentThread();
      const path = gitWorktreeOf(thread);
      if (thread && path) openWorktreeSettings(thread.envId, path);
    },
  };
  const move: PaletteCommand = {
    id: "action:move-to-worktree",
    label: t("worktree.move"),
    group,
    disabled: !active || !canMoveToWorktree(active),
    icon: "branch",
    run() {
      const thread = currentThread();
      if (thread) void moveThreadToWorktree(thread);
    },
  };
  return [
    ...(active?.branchPickerAvailable ? [{
      id: "action:switch-branch",
      label: t("branchPicker.switch"),
      keywords: ["git", "branch", "checkout"],
      group,
      icon: "branch" as const,
      disabled: !canOpenBranchPicker(active),
      run: () => openBranchPicker(active),
    }] : []),
    ...(gitWorktreeOf(active) ? [manage] : []),
    ...(active && hasLocalCheckout(active) ? [move] : []),
  ];
}

function projectSettings(group: string): PaletteCommand[] {
  const project = currentThread() ? projectOf(currentThread()) : newThreadProject();
  if (!project || isScratch(project)) return [];
  return [{
    id: "action:project-settings", label: t("settings.project.settings"), group, icon: "folder",
    run: () => openProjectSettings(project.envId, project.projectId),
  }];
}

function hereAsHome() {
  const thread = currentThread();
  const project = thread ? projectOf(thread) : newThreadProject();
  return project && !isScratch(project) ? { envId: project.envId, projectId: project.projectId } : undefined;
}

function newTask(group: string): PaletteCommand[] {
  const thread = currentThread();
  const project = thread && projectOfThread(thread.threadId, thread.envId);
  if (!project || !supportsProjectTasks(project.envId)) return [];
  return [{ id: "action:new-task", label: t("task.new"), group, icon: "plus", run: () => startTask(project) }];
}

function appCommands(): PaletteCommand[] {
  const group = t("search.actions");
  return [
    { id: "action:new", label: t("nav.newChat"), group, shortcut: shortcuts.newChat, disabled: source() === "pending", icon: "new-chat", run: startNewThreadHere },
    { id: "action:new-workstream", label: t("workstream.new"), group, disabled: !isLive(), icon: "project", run: () => openNewWorkstream(hereAsHome()) },
    ...newTask(group),
    { id: "action:open", label: t("sidebar.openWorkspace"), group, disabled: !isLive(), icon: "workspace-add", run: () => openAddProject("folder") },
    { id: "action:new-project", label: t("new.createProject"), keywords: [t("new.addProject")], group, disabled: !isLive(), icon: "workspace-add", run: () => openAddProject("blank") },
    { id: "action:pair-environment", label: t("remote.add"), group, icon: "plus", run: openAddMachine,
      keywords: [...addMachineEntry.terms("en"), ...addMachineEntry.terms("zh-CN")] },
    ...(localEnvironmentAvailable() ? [{
      id: "action:local-environment",
      label: localEnvironmentEntry.label(),
      keywords: [...localEnvironmentEntry.terms("en"), ...localEnvironmentEntry.terms("zh-CN")],
      group,
      icon: "laptop" as const,
      run: () => {
        openSettingEntry("machines", localEnvironmentEntry);
        setSettingsOpen(true);
      },
    }] : []),
    { id: "action:browse-prs", label: t("forge.pullRequests"), group, icon: "pull-request", run: () => openForgePage("pullRequests") },
    { id: "action:browse-issues", label: t("forge.issues"), group, icon: "info", run: () => openForgePage("issues") },
    {
      id: "action:check-updates", label: updateAction().label, keywords: [t("updates.check"), t("updates.everything"), t("updates.updateAll")],
      group, icon: updateAction().icon, run: () => {
        const action = updateAction();
        if (!action.press || !action.main) {
          openSetting("about");
          setSettingsOpen(true);
        }
        action.press?.();
      },
    },
    { id: "action:settings", label: t("nav.settings"), group, icon: "settings", run: () => setSettingsOpen(true) },
    { id: "action:usage", label: t("usage.open"), group, icon: "usage", run: () => openUsageSettings("tokens") },
    { id: "action:appearance", label: t("settings.page.appearance"), group, icon: "appearance", run: () => openSettings("appearance") },
    { id: "action:shortcuts", label: t("settings.page.shortcuts"), group, icon: "keyboard", run: () => openSettings("shortcuts") },
    { id: "action:agents", label: t("settings.page.agents"), group, icon: "agent", run: () => openProviderSettings() },
    ...projectSettings(group),
  ];
}

function panelSettings(): PaletteCommand[] {
  if (!hasQuery()) return [];
  const panels = [
    { name: "diffs", page: diffSettingsPage, rows: diffSettingsRows, icon: "diff" },
    { name: "browser", page: browserSettingsPage, rows: browserSettingsRows, icon: "web" },
  ] as const;
  return panels.flatMap(({ name, page, rows, icon }) => [page, ...rows()].map((entry) => ({
    id: `setting:${entry.id}`, label: entry.label(), group: page.label(), icon,
    keywords: (["en", "zh-CN"] as const).flatMap(entry.terms),
    run: () => {
      setSettingsOpen(true);
      if (entry === page) openSetting(name);
      else openSettingEntry(name, entry);
    },
  })));
}

function workbenchCommands(active: ThreadView | undefined): PaletteCommand[] {
  if (currentThreadId() === null) return [];
  const group = t("search.workbench");
  const compact: PaletteCommand = {
    id: "action:compact",
    label: t("context.compact"),
    group,
    disabled: !active || !compactReady(active),
    icon: "collapse-all",
    run() {
      const thread = currentThread();
      if (thread) report(compactThread(thread), failureText, threadFailure(thread));
    },
  };
  return [
    { id: "action:workbench", label: chatSide().open ? t("workbench.hide") : t("workbench.show"), group, shortcut: shortcuts.workbench, icon: chatSide().open ? "workbench-on" : "workbench", run: toggleSide },
    ...(toolsOffered() ? [{ id: "action:details", label: detailsOpen() ? t("details.hide") : t("details.show"), group, shortcut: shortcuts.details, icon: "details" as const, run: toggleDetails }] : []),
    ...(active && !hasWorkbench(active) ? [] : [{ id: "action:maximize", label: t("workbench.maximize"), group, shortcut: shortcuts.maximize, icon: "maximize" as const, run: toggleWorkbenchMaximized }]),
    ...(active && compactSupported(active) ? [compact] : []),
    ...(nativeBrowser && active && hasWorkbench(active) ? [{ id: "action:browser", label: t("browser.recent"), group, icon: "web" as const, disabled: launcherBlocked("browser") !== null,
      run: () => void openRecentBrowser(active) }] : []),
    ...(activeWorkbenchPane()?.kind === "browser" ? [{ id: "action:annotate", label: t("browser.annotate"), group, icon: "rename" as const, run: annotateCurrent }] : []),
    ...(active && !hasWorkbench(active) ? [] : launcherEntries()).map((entry): PaletteCommand => ({
      id: `action:launch-${entry.kind}`,
      label: entry.kind === "browser" ? t("browser.newTab") : entry.label(),
      group,
      shortcut: entry.shortcut,
      disabled: launcherBlocked(entry.kind) !== null,
      icon: entry.icon,
      run: () => launch(entry.kind),
    })),
  ];
}

function initializeCommand(active: ThreadView | undefined, draft: GitInitTarget | undefined): PaletteCommand[] {
  const summary = summaryOf(active);
  if (active && (summary?.repo !== false || summary.error || active.gitStatus)) return [];
  const target = active ? threadGitInitTarget(active) : draft;
  return target ? [{
    id: "action:git-initialize",
    label: t("git.action.initialize"),
    keywords: ["Git", "repository"],
    group: t("search.gitCommands"),
    icon: "branch",
    disabled: initializeGit.busy(),
    run: () => void initializeGit(target),
  }] : [];
}

function gitSettings(): PaletteCommand[] {
  const group = t("search.gitSettings");
  const setting = (page: SettingsPage, entry: SettingEntry): PaletteCommand => ({
    id: `setting:${entry.id}`,
    label: entry.label(),
    keywords: [...entry.terms("en"), ...entry.terms("zh-CN")],
    group,
    icon: "settings",
    run() {
      openSettingEntry(page, entry);
      setSettingsOpen(true);
    },
  });
  return [
    { id: "action:source-control", label: t("settings.page.git"), keywords: gitSettingsPage.terms("en"), group, icon: "branch", run: openGitSettings },
    ...(hasQuery() ? [
      ...gitRows().map((entry) => setting("git", entry)),
      ...worktreeGitRows().map((entry) => setting("worktrees", entry)),
    ] : []),
    { id: "action:worktrees", label: t("settings.worktree.manage"), group, icon: "settings", run: () => openWorktreeSettings() },
  ];
}

function gitCommands(active: ThreadView | undefined, draft: GitInitTarget | undefined): PaletteCommand[] {
  const group = t("search.gitCommands");
  const prProject = active ? projectOf(active) : newThreadProject();
  const actions: PaletteCommand[] = [
    { id: "action:clone-project", label: t("clone.title"), keywords: ["git clone", "GitHub", t("new.addProject"), t("clone.url")],
      group, disabled: !isLive(), icon: "branch", run: () => openAddProject("clone") },
  ];
  if (active && hasWorkbench(active) && (active.gitStatus || summaryOf(active)?.repo)) {
    actions.push({ id: "action:git-changes", label: t("search.gitChanges"), keywords: ["git diff", "commit", "提交"],
      group, icon: "diff", run: () => openWorkbench("changes") });
  }
  if (active && isLive() && !active.archived) {
    actions.push({
      id: "action:pull-requests", label: t("pr.manage"), keywords: ["GitHub", "merge", "branch"],
      group, icon: "pull-request", run: () => showPullRequests(active),
    }, {
      id: "action:issues", label: t("issue.manage"), keywords: ["GitHub"],
      group, icon: "info", run: () => showIssues(active),
    });
  }
  if (canOpenPullRequestThread(prProject)) {
    actions.push({ id: "action:pr-thread", label: t("prThread.open"), keywords: ["GitHub", "branch", "review"],
      group, icon: "pull-request", run: () => openPullRequestThread(prProject) });
  }
  return [...actions, ...worktreeCommands(active), ...initializeCommand(active, draft)];
}

function paletteCommands(draft: GitInitTarget | undefined, chats: PaletteCommand[], done: PaletteCommand[]): PaletteCommand[] {
  const active = currentThread();
  return [
    ...appCommands(), ...gitSettings(), ...gitCommands(active, draft), ...panelSettings(),
    ...(active && offersMove(active) ? [{
      id: "action:move-to-machine", label: t("move.title"), keywords: ["handoff", "move", "移交", "机器"],
      group: t("search.chats"), icon: "laptop" as const, disabled: !canMove(active),
      run: () => showMove(active),
    }] : []),
    ...chats, ...workspaceCommands(), ...workbenchCommands(active), ...providerCommands(), ...done,
  ];
}

function Row(props: { command: PaletteCommand }) {
  return (
    <View class="h-8 w-full flex-row items-center gap-2">
      <Icon name={props.command.icon} tone="3" />
      <Txt grow lines={1}>
        {props.command.label}
      </Txt>
      <If when={props.command.machine}>
        {(name) => (
          <View class="max-w-36 min-w-0 shrink flex-row items-center gap-1">
            <Icon name="laptop" size={14} tone="3" />
            <Txt size="small" tone="2" lines={1} shrink>{name()}</Txt>
          </View>
        )}
      </If>
      <If when={props.command.thread}>
        {(found) => (
          <Txt size="small" tone="4" tabular>
            {formatAge(found().updatedAt, Date.now())}
          </Txt>
        )}
      </If>
      <If when={props.command.shortcut}>{(keys) => <Kbd keys={keys()} />}</If>
    </View>
  );
}

export function SearchPalette() {
  const cache = computed(() => searchOpen() ? new WeakMap<ThreadView, PaletteCommand>() : null);
  const chats = computed(() => {
    const open = cache();
    if (!open) return [];
    const active = threads().filter(thread => thread.creationSource !== "sideChat" && !thread.done);
    return chatCommands(open, active, t("search.chats"));
  });
  const done = computed(() => {
    const open = cache();
    if (!open) return [];
    const finished = finishedChats();
    return [...chatCommands(open, finished.done, t("sidebar.done")), ...chatCommands(open, finished.archived, t("sidebar.archived"))];
  });
  const commands = computed(() => searchOpen() ? paletteCommands(isComposingNew() ? draftGitTarget() : undefined, chats(), done()) : []);
  const byId = computed(() => new Map(commands().map((command) => [command.id, command])));
  return (
    <CommandPalette
      testID="search-dialog"
      listTestID="search-command"
      open={searchOpen()}
      items={commands()}
      query={query()}
      placeholder={t("search.placeholder")}
      accessibilityLabel={t("nav.search")}
      empty={<Txt tone="3">{t("search.empty")}</Txt>}
      renderItem={(entry) => <If when={byId().get(entry.id)}>{(command) => <Row command={command()} />}</If>}
      onOpenChange={setSearchOpen}
      onQueryChange={(value) => query.set(value)}
      onSelect={(id) => {
        const command = byId().get(id);
        setSearchOpen(false);
        command?.run();
      }}
    />
  );
}
