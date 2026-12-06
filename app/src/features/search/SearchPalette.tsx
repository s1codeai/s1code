import { openProviderSettings } from "../settings/SettingsView";
import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge } from "../../i18n/format";
import { LOCAL, agents, currentThread, currentThreadId, openThread, projectOf, source, startNewThread, threads, workspaces as workspaceList, type ThreadView } from "../../store/client";
import { CommandPalette, type CommandEntry, type CommandItem } from "../../ui/CommandPalette";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Kbd } from "../../ui/Kbd";
import { Txt } from "../../ui/Txt";
import { canMoveToWorktree, hasLocalCheckout, moveThreadToWorktree } from "../sidebar/worktree";
import { pickProject } from "../newthread/actions";
import { agentName, workspaceName } from "../shell/names";
import {
  detailsOpen,
  focusWorktreeSettings,
  openUsageSettings,
  openSideChat,
  searchOpen,
  setSearchOpen,
  setSettingsOpen,
  toggleDetails,
  toggleWorkbench,
  toggleWorkbenchMaximized,
  workbenchOpen,
} from "../shell/state";
import { launch, launcherBlocked, launcherEntries, type LauncherKind } from "../workbench/actions";
import { compactReady, compactSupported, compactThread } from "../workbench/compact";
import { reportAsync } from "../shell/feedback";


const query = signal("");

export function openSearch() {
  query.set("");
  setSearchOpen(true);
}

export function toggleSearch() {
  if (searchOpen()) setSearchOpen(false);
  else openSearch();
}

function threadOf(id: string): ThreadView | undefined {
  return threads().find((thread) => `thread:${thread.threadId}` === id);
}

function items(): CommandItem[] {
  const live = source() === "live";
  const chats = threads().filter((thread) => thread.creationSource !== "sideChat").map((thread) => ({
    id: `thread:${thread.threadId}`,
    label: thread.title || t("thread.untitled"),
    keywords: [agentName(thread.agentId), workspaceName(projectOf(thread))],
    group: t("search.chats"),
  }));
  const workspaces = workspaceList().map((project) => ({
    id: `workspace:${project.projectId}`,
    label: t("sidebar.newChatIn", { name: project.name }),
    keywords: [project.name, project.workspaceRoot],
    group: t("search.workspaces"),
    disabled: source() === "pending",
  }));
  const active = currentThread();
  const providers = agents().map((agent) => ({
    id: `provider:${agent.agentId}`,
    label: agent.name,
    keywords: [agent.agentId, agent.kind, t("settings.page.providers")],
    group: t("settings.page.providers"),
  }));
  const actions = [
    ...(active?.envId === LOCAL && active.worktreePath ? [{
      id: "action:worktree-settings", label: t("worktree.openManagement"), group: t("search.workbench"),
    }] : []),
    ...(active && hasLocalCheckout(active) ? [{
      id: "action:move-to-worktree", label: t("worktree.move"), group: t("search.workbench"),
      disabled: !canMoveToWorktree(active),
    }] : []),
    { id: "action:new", label: t("nav.newChat"), group: t("search.actions"), shortcut: "mod+n", disabled: source() === "pending" },
    { id: "action:open", label: t("sidebar.openWorkspace"), group: t("search.actions"), disabled: !live },
    { id: "action:settings", label: t("nav.settings"), group: t("search.actions") },
    { id: "action:usage", label: t("usage.open"), group: t("search.actions") },
    { id: "action:providers", label: t("settings.page.providers"), group: t("search.actions") },
    { id: "action:worktrees", label: t("settings.worktree.manage"), group: t("search.actions") },
    ...(currentThreadId() === null
      ? []
      : [
          { id: "action:workbench", label: workbenchOpen() ? t("workbench.hide") : t("workbench.show"), group: t("search.workbench"), shortcut: "mod+alt+b" },
          { id: "action:details", label: detailsOpen() ? t("details.hide") : t("details.show"), group: t("search.workbench"), shortcut: "mod+shift+b" },
          { id: "action:maximize", label: t("workbench.maximize"), group: t("search.workbench"), shortcut: "mod+alt+e" },
          ...(active && compactSupported(active) ? [{
            id: "action:compact", label: t("context.compact"), group: t("search.workbench"), disabled: !compactReady(active),
          }] : []),
          ...launcherEntries.map((entry) => ({
            id: `action:launch-${entry.kind}`,
            label: entry.label(),
            group: t("search.workbench"),
            shortcut: entry.shortcut,
            disabled: launcherBlocked(entry.kind) !== null,
          })),
        ]),
  ];
  return [...chats, ...workspaces, ...actions, ...providers];
}

function iconOf(id: string): IconName {
  if (id.startsWith("thread:")) return "chat";
  if (id.startsWith("workspace:")) return "folder";
  if (id === "action:workbench") return "workbench";
  if (id === "action:details") return "details";
  if (id === "action:maximize") return "maximize";
  if (id === "action:compact") return "collapse-all";
  if (id === "action:usage") return "usage";
  if (id.startsWith("action:launch-")) return launcherEntries.find((entry) => `action:launch-${entry.kind}` === id)?.icon ?? "workbench";
  if (id === "action:new") return "new-chat";
  if (id === "action:open") return "workspace-add";
  if (id === "action:move-to-worktree" || id === "action:worktree-settings") return "branch";
  return "settings";
}

function run(id: string) {
  setSearchOpen(false);
  const thread = threadOf(id);
  if (thread) {
    const parent = thread.parentThreadId
      ? threads().find((candidate) => candidate.threadId === thread.parentThreadId && candidate.envId === thread.envId)
      : undefined;
    if (parent) {
      openSideChat(thread.threadId, thread.envId, parent.threadId);
      if (currentThreadId() !== parent.threadId) openThread(parent.threadId, parent.envId);
    } else {
      openThread(thread.threadId, thread.envId);
    }
  } else if (id.startsWith("workspace:")) startNewThread(id.slice("workspace:".length));
  else if (id === "action:new") startNewThread();
  else if (id === "action:open") pickProject();
  else if (id === "action:settings") setSettingsOpen(true);
  else if (id === "action:usage") openUsageSettings("tokens");
  else if (id === "action:providers") openProviderSettings();
  else if (id.startsWith("provider:")) openProviderSettings(id.slice("provider:".length));
  else if (id === "action:worktrees") focusWorktreeSettings();
  else if (id === "action:worktree-settings") {
    const path = currentThread()?.worktreePath;
    if (path) focusWorktreeSettings(path);
  }
  else if (id === "action:move-to-worktree") {
    const active = currentThread();
    if (active) void moveThreadToWorktree(active);
  }
  else if (id === "action:workbench") toggleWorkbench();
  else if (id === "action:details") toggleDetails();
  else if (id === "action:maximize") toggleWorkbenchMaximized();
  else if (id === "action:compact") {
    const active = currentThread();
    if (active) reportAsync(compactThread(active));
  }
  else if (id.startsWith("action:launch-")) launch(id.slice("action:launch-".length) as LauncherKind);
}

function Row(props: { entry: CommandEntry }) {
  const thread = () => threadOf(props.entry.id);
  return (
    <View class="h-8 w-full flex-row items-center gap-2">
      <Icon name={iconOf(props.entry.id)} tone="3" />
      <Txt grow lines={1}>
        {props.entry.label}
      </Txt>
      <If when={thread()}>
        {(found) => (
          <Txt size="small" tone="4" tabular>
            {formatAge(found().updatedAt, Date.now())}
          </Txt>
        )}
      </If>
      <If when={props.entry.shortcut}>{(keys) => <Kbd keys={keys()} />}</If>
    </View>
  );
}

export function SearchPalette() {
  return (
    <CommandPalette
      testID="search-dialog"
      listTestID="search-command"
      open={searchOpen()}
      items={items()}
      query={query()}
      placeholder={t("search.placeholder")}
      accessibilityLabel={t("nav.search")}
      empty={<Txt tone="3">{t("search.empty")}</Txt>}
      renderItem={(entry) => <Row entry={entry} />}
      onOpenChange={setSearchOpen}
      onQueryChange={(value) => query.set(value)}
      onSelect={run}
    />
  );
}
