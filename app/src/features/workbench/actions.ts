import { t } from "nsh/i18n";
import type { IconName } from "../../ui/icons";
import { agentOf, allThreads, isOnline, threadKey, threadOf } from "../../store/session";
import { task } from "../../lib/reactive";
import { cancelRun, deleteThread, sendMessage } from "../../store/threads";
import { currentThread, forgePage } from "../../store/selection";
import type { ThreadRef, ThreadView } from "../../store/types";
import { openTerminal, terminalClose, terminalList } from "../../store/terminal";
import { forkThread } from "../../store/workbench";
import { askChoice, askConfirm } from "../../shared/confirm";
import { report, reportAsync } from "../../shared/feedback";
import {
  activeWorkbenchPane,
  closeWorkbenchPane,
  forgetPane,
  openSideChat,
  openThreadPullRequests,
  openTerminalPane,
  openWorkbench,
  recentlyFocusedChats,
  recentPaneIds,
  hideWorkbench,
  workbenchOwner,
  type WorkbenchPane,
} from "../../shared/panes";
import { appendDraftContext, draftContext, draftOf, setDraft, requestDraftFocus } from "../../shared/drafts";
import { sideScope } from "../thread/scope";
import { stageTexts, worktreeMessages } from "../thread/WorktreeSetup";
import type { SelectionRecord } from "./selection";
import { activeSelection } from "./selectionState";
import { shortcuts } from "../../shared/shortcuts";
import { crewRows } from "./crew";

export type LauncherKind = "changes" | "history" | "files" | "terminal" | "pr" | "linked" | "crew" | "side";

export type LauncherEntry = { kind: LauncherKind; icon: IconName; label: () => string; key: string; shortcut?: string };

const entries: LauncherEntry[] = [
  { kind: "changes", icon: "diff", label: () => t("workbench.diff"), key: "d", shortcut: shortcuts.changes },
  { kind: "history", icon: "commit", label: () => t("workbench.history"), key: "h" },
  { kind: "files", icon: "folder", label: () => t("workbench.files"), key: "f", shortcut: shortcuts.files },
  { kind: "terminal", icon: "terminal", label: () => t("workbench.terminal"), key: "t", shortcut: shortcuts.terminal },
  { kind: "pr", icon: "pull-request", label: () => t("workbench.pr"), key: "p" },
  { kind: "linked", icon: "pull-request", label: () => t("workbench.linked"), key: "l" },
  { kind: "crew", icon: "subagents", label: () => t("tools.crew"), key: "c" },
  { kind: "side", icon: "chat", label: () => t("workbench.sideChat"), key: "s", shortcut: shortcuts.sideChat },
];

export const isSideChat = (thread: ThreadView | undefined) => thread?.creationSource === "sideChat";

export function launcherEntries() {
  return entries.filter((entry) => entry.kind !== "crew" || launcherBlocked(entry.kind) === null);
}

export const launcherKeys = () => Object.fromEntries(entries.map((entry) => [entry.key, () => launch(entry.kind)]));

function workspaceBlocked(thread: ThreadView) {
  if (!isOnline(thread.envId)) return t("failure.disconnected");
  if (thread.archived) return t("crew.archived");
  if (thread.worktreeSetup) return stageTexts[thread.worktreeSetup]();
  if (thread.worktreeRecovery) return worktreeMessages[thread.worktreeRecovery]();
  if (thread.worktreeRemoved) return t("thread.worktreeUnavailable");
  return null;
}

function sideChatBlocked(thread: ThreadView) {
  if (isSideChat(thread)) return t("workbench.launcher.sideInSide");
  if (!thread.hasActivity) return t("workbench.launcher.sideNeedsMessage");
  if (agentOf(thread.agentId, thread.envId)?.enabled === false) return t("failure.agentDisabled");
  return workspaceBlocked(thread);
}

export function launcherBlocked(kind: LauncherKind): string | null {
  const thread = currentThread();
  if (!thread) return t("workbench.launcher.noThread");
  if (kind === "pr" && !thread.pullRequests.length) return t("pr.noLink");
  if (kind === "crew" && !crewRows(thread, allThreads()).length) return t("crew.empty");
  if (kind === "side") return sideChatBlocked(thread);
  if (kind === "terminal") return workspaceBlocked(thread);
  return null;
}

const launchTerminal = task(async (thread: ThreadView, reuse: boolean) => {
  const current = () => threadKey(thread) === workbenchOwner() && launcherBlocked("terminal") === null;
  if (!current()) return;
  if (reuse) {
    const list = await terminalList(thread.threadId, thread.envId);
    if (!current()) return;
    if (list.error) {
      report({ ok: false, code: list.error });
      return;
    }
    const live = list.terminals.filter((entry) => entry.threadId === thread.threadId && entry.exited == null);
    const recent = recentPaneIds().find((id) => live.some((entry) => id === `term:${entry.terminalId}`));
    const target = live.find((entry) => recent === `term:${entry.terminalId}`) ?? live.at(-1);
    if (target) {
      openTerminalPane(target.terminalId);
      return;
    }
  }
  const summary = await openTerminal(thread.threadId, thread.envId);
  if (!current()) return;
  if (summary.error || !summary.terminalId) {
    report({ ok: false, code: summary.error ?? "internal" });
    return;
  }
  openTerminalPane(summary.terminalId);
});

export const openRecentTerminal = (thread: ThreadView) => launchTerminal(thread, true);

function sideChatOf(thread: ThreadView | undefined, parent: ThreadView) {
  return thread?.envId === parent.envId && thread.parentThreadId === parent.threadId && isSideChat(thread) && !thread.archived;
}

export function sideChats(parent: ThreadView | undefined) {
  if (!parent || isSideChat(parent)) return [];
  return allThreads().filter((thread) => sideChatOf(thread, parent)).sort((a, b) => b.updatedAt - a.updatedAt);
}

function recentSideChat(parent: ThreadView, includeClosed: boolean) {
  if (isSideChat(parent)) return undefined;
  const recent = recentlyFocusedChats().map(paneThread).find((thread) => sideChatOf(thread, parent));
  if (recent || !includeClosed) return recent;
  return sideChats(parent)[0];
}

export const canOpenSideChat = (thread: ThreadView) => sideChatBlocked(thread) === null || !!recentSideChat(thread, true);

export const openRecentSideChat = task(async (thread: ThreadView) => {
  if (threadKey(thread) !== workbenchOwner()) return;
  const recent = recentSideChat(thread, true);
  if (recent) openSideChat(recent.threadId, recent.envId, thread.threadId);
  else await newSideChat();
});

async function createSideChat(thread: ThreadView): Promise<string | undefined> {
  const result = await forkThread(thread);
  if (!result.ok || !result.id) {
    report(result);
    return undefined;
  }
  return result.id;
}

export async function newSideChat(question?: string): Promise<boolean> {
  const thread = currentThread();
  if (!thread || launcherBlocked("side")) return false;
  const text = question?.trim();
  const context = text ? draftContext(thread, text) : undefined;
  const threadId = await createSideChat(thread);
  if (!threadId) return false;
  openSideChat(threadId, thread.envId, thread.threadId);
  if (text) {
    const sent = await sendMessage(thread.envId, threadId, text, { draftContext: context });
    if (!sent.ok) {
      report(sent);
      return false;
    }
  }
  return true;
}

export function newSideChatFromSelection() {
  const pane = activeWorkbenchPane();
  const thread = currentThread();
  const selection = pane && thread ? activeSelection(thread.threadId, pane.id) : null;
  if (selection) void addToSideChat(selection, true);
  else void newSideChat();
}

export function launch(kind: LauncherKind) {
  if (launcherBlocked(kind)) return;
  const thread = currentThread();
  if (!thread) return;
  if (kind === "pr" || kind === "linked") forgePage.set(null);
  if (kind === "changes" || kind === "files" || kind === "history" || kind === "linked" || kind === "crew") openWorkbench(kind);
  else if (kind === "terminal") void launchTerminal(thread, false);
  else if (kind === "side") void newSideChat();
  else if (kind === "pr") openThreadPullRequests(thread);
}

export function toggleLauncherKind(kind: "terminal") {
  const thread = currentThread();
  if (activeWorkbenchPane()?.kind === kind) hideWorkbench();
  else if (thread) void openRecentTerminal(thread);
}

export function paneThread(pane: Extract<WorkbenchPane, { kind: "chat" }>) {
  return threadOf(pane.threadId, pane.envId);
}

export async function closePane(pane: WorkbenchPane) {
  if (pane.kind === "terminal") {
    const thread = currentThread();
    const summary = thread ? (await terminalList(thread.threadId, thread.envId)).terminals.find((entry) => entry.terminalId === pane.terminalId) : undefined;
    if (summary?.process && summary.exited == null) {
      const ok = await askConfirm({
        title: t("terminal.closeTitle"),
        target: { icon: "terminal", name: summary.process },
        body: t("terminal.closeBody"),
        action: t("terminal.closeAction"),
        destructive: true,
      });
      if (!ok) return;
    }
    closeWorkbenchPane(pane.id);
    if (thread) void reportAsync(terminalClose(pane.terminalId, thread.envId));
    return;
  }
  if (pane.kind === "chat") {
    const thread = paneThread(pane);
    if (thread && isSideChat(thread) && !thread.hasActivity && !thread.busy) {
      closeWorkbenchPane(pane.id);
      forgetPane(pane.id);
      setDraft(thread, "");
      void reportAsync(deleteThread(thread));
      return;
    }
    if (thread?.busy) {
      const choice = await askChoice({
        title: t("sideChat.closeTitle"),
        target: { icon: "chat", name: thread.title || t("sideChat.untitled") },
        body: t("sideChat.closeBody"),
        action: t("sideChat.stopAndClose"),
        secondary: t("sideChat.keepRunning"),
      });
      if (choice === "cancel") return;
      if (choice === "accept") void reportAsync(cancelRun(thread.envId, thread.threadId));
    }
  }
  closeWorkbenchPane(pane.id);
}

export function sideQuestion(text: string): string | null {
  const match = /^\/(side|btw)(?:\s+([\s\S]*))?$/.exec(text.trim());
  if (!match) return null;
  return (match[2] ?? "").trim();
}

function addSelection(target: ThreadRef, record: SelectionRecord) {
  if (appendDraftContext(target, { ...record, version: 1, contextId: "" })) {
    requestDraftFocus(target);
  } else {
    report({ ok: false }, () => t("context.addFailed"));
  }
}

export function addToChat(record: SelectionRecord) {
  const thread = currentThread();
  if (thread) addSelection(thread, record);
}

export async function addToSideChat(record: SelectionRecord, alwaysNew = false) {
  const parent = currentThread();
  if (!parent || launcherBlocked("side")) return;
  const existing = alwaysNew ? undefined : recentSideChat(parent, false);
  const threadId = existing?.threadId ?? await createSideChat(parent);
  if (!threadId) return;
  openSideChat(threadId, parent.envId, parent.threadId);
  addSelection({ envId: parent.envId, threadId }, record);
}

export function sideChatAnswer(): string {
  const answer = sideScope
    .itemIds()
    .map((id) => sideScope.item(id))
    .findLast((item) => item?.kind === "agentMsg" && item.text.trim().length > 0);
  return answer?.text.trim() ?? "";
}

function quoteLead(draft: string): string {
  if (draft.length === 0 || draft.endsWith("\n\n")) return "";
  return draft.endsWith("\n") ? "\n" : "\n\n";
}

export function bringToMainChat(title: string) {
  const thread = currentThread();
  const answer = sideChatAnswer();
  const side = sideScope.thread();
  if (!thread || !answer || !side || !isSideChat(side) || side.envId !== thread.envId || side.parentThreadId !== thread.threadId) return;
  const quoted = answer
    .split("\n")
    .map((line) => (line.length > 0 ? `> ${line}` : ">"))
    .join("\n");
  const draft = draftOf(thread);
  const lead = quoteLead(draft);
  setDraft(thread, `${draft}${lead}${t("sideChat.fromSideChat", { title })}\n${quoted}\n\n`);
}
