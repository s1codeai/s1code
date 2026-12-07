import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge } from "../../i18n/format";
import { detailsOpen, toggleDetails } from "../../shared/layout";
import { focusWorktreeSettings, openUsageSettings, searchOpen, setSearchOpen, setSettingsOpen } from "../../shared/dialogs";
import { toggleWorkbench, toggleWorkbenchMaximized, workbenchOpen } from "../../shared/panes";
import { shortcuts } from "../../shared/shortcuts";
import { currentThread, currentThreadId, isComposingNew, newThreadProject, startNewThread } from "../../store/selection";
import { LOCAL, agents, isLive, projectOf, source, threads, workspaces } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { CommandPalette, type CommandItem } from "../../ui/CommandPalette";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Kbd } from "../../ui/Kbd";
import { Txt } from "../../ui/Txt";
import { openCloneProject, openNewProject, pickProject } from "../newthread/actions";
import { canOpenPullRequestThread, openPullRequestThread } from "../newthread/PullRequestThreadDialog";
import { createNewThreadGitOptions } from "../newthread/git";
import { openProviderSettings, openSourceControlSettings } from "../settings/SettingsView";
import { diffSettingsPage, diffSettingsRows } from "../settings/pages/Diffs";
import { gitFetchIntervalEntry } from "../settings/pages/Environment";
import { autoPullEntry, submodulesEntry } from "../settings/pages/Workspaces";
import { branchNamingEntry } from "../settings/pages/BranchNaming";
import { openForgePage } from "../shell/navigation";
import { openSetting } from "../settings/navigation";
import { reportAsync } from "../../shared/feedback";
import { agentName, threadTitle, workspaceName } from "../../shared/names";
import { revealThread } from "../shell/navigation";
import { canMoveToWorktree, hasLocalCheckout, moveThreadToWorktree } from "../sidebar/worktree";
import { launch, launcherBlocked, launcherEntries } from "../workbench/actions";
import { compactReady, compactSupported, compactThread } from "../workbench/compact";
import { showPullRequests } from "../thread/PullRequests";
import { showIssues } from "../thread/Issues";
import { canOpenBranchPicker, openBranchPicker } from "../workbench/BranchPicker";
import { initializeGit, summaryOf, threadGitInitTarget, type GitInitTarget } from "../workbench/git";

type PaletteCommand = CommandItem & { icon: IconName; thread?: ThreadView; run: () => void };

const query = signal("");

export function openSearch() {
  query.set("");
  setSearchOpen(true);
}

export function toggleSearch() {
  if (searchOpen()) setSearchOpen(false);
  else openSearch();
}

function chatCommands(): PaletteCommand[] {
  return threads().filter((thread) => thread.creationSource !== "sideChat").map((thread) => ({
    id: `thread:${thread.threadId}`,
    label: threadTitle(thread),
    keywords: [agentName(thread.agentId), workspaceName(projectOf(thread))],
    group: t("search.chats"),
    icon: "chat",
    thread,
    run: () => revealThread(thread),
  }));
}

function workspaceCommands(): PaletteCommand[] {
  return workspaces().map((project) => ({
    id: `workspace:${project.projectId}`,
    label: t("sidebar.newChatIn", { name: project.name }),
    keywords: [project.name, project.workspaceRoot],
    group: t("search.workspaces"),
    disabled: source() === "pending",
    icon: "folder",
    run: () => startNewThread(project.projectId),
  }));
}

function providerCommands(): PaletteCommand[] {
  return agents().map((agent) => ({
    id: `provider:${agent.agentId}`,
    label: agent.name,
    keywords: [agent.agentId, agent.kind, t("settings.page.providers")],
    group: t("settings.page.providers"),
    icon: "settings",
    run: () => openProviderSettings(agent.agentId),
  }));
}

function worktreeCommands(active: ThreadView | undefined): PaletteCommand[] {
  const group = t("search.workbench");
  const manage: PaletteCommand = {
    id: "action:worktree-settings",
    label: t("worktree.openManagement"),
    group,
    icon: "branch",
    run() {
      const path = currentThread()?.worktreePath;
      if (path) focusWorktreeSettings(path);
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
      group,
      icon: "branch" as const,
      disabled: !canOpenBranchPicker(active),
      run: () => openBranchPicker(active),
    }] : []),
    ...(active?.envId === LOCAL && active.worktreePath ? [manage] : []),
    ...(active && hasLocalCheckout(active) ? [move] : []),
  ];
}

function appCommands(): PaletteCommand[] {
  const group = t("search.actions");
  return [
    { id: "action:new", label: t("nav.newChat"), group, shortcut: shortcuts.newChat, disabled: source() === "pending", icon: "new-chat", run: () => startNewThread() },
    { id: "action:open", label: t("sidebar.openWorkspace"), group, disabled: !isLive(), icon: "workspace-add", run: pickProject },
    { id: "action:new-project", label: t("new.createProject"), keywords: [t("new.addProject")], group, disabled: !isLive(), icon: "workspace-add", run: openNewProject },
    { id: "action:clone-project", label: t("clone.title"), keywords: [t("new.addProject"), t("clone.url")], group, disabled: !isLive(), icon: "branch", run: openCloneProject },
    { id: "action:browse-prs", label: t("forge.pullRequests"), group, icon: "pull-request", run: () => openForgePage("pullRequests") },
    { id: "action:browse-issues", label: t("forge.issues"), group, icon: "info", run: () => openForgePage("issues") },
    { id: "action:settings", label: t("nav.settings"), group, icon: "settings", run: () => setSettingsOpen(true) },
    ...[diffSettingsPage, ...diffSettingsRows()].map((entry): PaletteCommand => ({
      id: `setting:${entry.id}`, label: entry.label(), group, icon: "diff",
      keywords: (["en", "zh-CN"] as const).flatMap(entry.terms),
      run: () => {
        setSettingsOpen(true);
        openSetting("diffs", entry === diffSettingsPage ? undefined : entry.id);
      },
    })),
    {
      id: "setting:worktree-submodules", label: submodulesEntry.label(), group, icon: "branch",
      keywords: ["Git", "Worktree"],
      run: () => {
        setSettingsOpen(true);
        openSetting("workspaces", submodulesEntry.id);
      },
    },
    {
      id: "setting:branch-naming", label: branchNamingEntry.label(), group, icon: "branch",
      keywords: [t("settings.branchNamingPrefix"), t("settings.branchNamingInstructions")],
      run: () => {
        setSettingsOpen(true);
        openSetting("workspaces", branchNamingEntry.id);
      },
    },
    {
      id: "setting:auto-pull", label: autoPullEntry.label(), group, icon: "pull",
      keywords: ["Git"],
      run: () => {
        setSettingsOpen(true);
        openSetting("workspaces", autoPullEntry.id);
      },
    },
    {
      id: "setting:git-fetch-interval", label: t("settings.gitFetchInterval"), group, icon: "settings",
      keywords: [t("settings.backgroundActivity")],
      run: () => {
        setSettingsOpen(true);
        openSetting("environment", gitFetchIntervalEntry.id);
      },
    },
    { id: "action:usage", label: t("usage.open"), group, icon: "usage", run: () => openUsageSettings("tokens") },
    { id: "action:providers", label: t("settings.page.providers"), group, icon: "settings", run: () => openProviderSettings() },
    {
      id: "action:source-control",
      label: t("settings.page.sourceControl"),
      keywords: [t("settings.commit.style"), t("settings.commit.writerModel"), t("settings.commit.textModel")],
      group,
      icon: "branch",
      run: openSourceControlSettings,
    },
    { id: "action:worktrees", label: t("settings.worktree.manage"), group, icon: "settings", run: () => focusWorktreeSettings() },
  ];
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
      if (thread) reportAsync(compactThread(thread));
    },
  };
  return [
    { id: "action:workbench", label: workbenchOpen() ? t("workbench.hide") : t("workbench.show"), group, shortcut: shortcuts.workbench, icon: "workbench", run: toggleWorkbench },
    { id: "action:details", label: detailsOpen() ? t("details.hide") : t("details.show"), group, shortcut: shortcuts.details, icon: "details", run: toggleDetails },
    { id: "action:maximize", label: t("workbench.maximize"), group, shortcut: shortcuts.maximize, icon: "maximize", run: toggleWorkbenchMaximized },
    ...(active && compactSupported(active) ? [compact] : []),
    ...(active && isLive() && !active.archived ? [{
      id: "action:pull-requests", label: t("pr.manage"), group, icon: "pull-request" as const,
      run: () => showPullRequests(active),
    }, {
      id: "action:issues", label: t("issue.manage"), group, icon: "info" as const,
      run: () => showIssues(active),
    }] : []),
    ...launcherEntries.map((entry): PaletteCommand => ({
      id: `action:launch-${entry.kind}`,
      label: entry.label(),
      group,
      shortcut: entry.shortcut,
      disabled: launcherBlocked(entry.kind) !== null,
      icon: entry.icon,
      run: () => launch(entry.kind),
    })),
  ];
}

function gitCommands(active: ThreadView | undefined, draft: GitInitTarget | undefined): PaletteCommand[] {
  const summary = summaryOf(active);
  if (active && (summary?.repo !== false || summary.error || active.gitStatus)) return [];
  const target = active ? threadGitInitTarget(active) : draft;
  return target ? [{
    id: "action:git-initialize",
    label: t("git.action.initialize"),
    group: t("search.workbench"),
    icon: "branch",
    disabled: initializeGit.busy(),
    run: () => void initializeGit(target),
  }] : [];
}

function paletteCommands(draft: GitInitTarget | undefined): PaletteCommand[] {
  const active = currentThread();
  const prProject = active ? projectOf(active) : newThreadProject();
  const pullRequest: PaletteCommand[] = canOpenPullRequestThread(prProject) ? [{
    id: "action:pr-thread", label: t("prThread.open"), group: t("search.workbench"), icon: "pull-request",
    run: () => openPullRequestThread(prProject),
  }] : [];
  return [
    ...chatCommands(),
    ...workspaceCommands(),
    ...worktreeCommands(active),
    ...gitCommands(active, draft),
    ...pullRequest,
    ...appCommands(),
    ...workbenchCommands(active),
    ...providerCommands(),
  ];
}

function Row(props: { command: PaletteCommand }) {
  return (
    <View class="h-8 w-full flex-row items-center gap-2">
      <Icon name={props.command.icon} tone="3" />
      <Txt grow lines={1}>
        {props.command.label}
      </Txt>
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
  const draft = createNewThreadGitOptions(() => searchOpen() && isComposingNew());
  const commands = computed(() => paletteCommands(draft.initTarget()));
  const find = (id: string) => commands().find((command) => command.id === id);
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
      renderItem={(entry) => <If when={find(entry.id)}>{(command) => <Row command={command()} />}</If>}
      onOpenChange={setSearchOpen}
      onQueryChange={(value) => query.set(value)}
      onSelect={(id) => {
        setSearchOpen(false);
        find(id)?.run();
      }}
    />
  );
}
