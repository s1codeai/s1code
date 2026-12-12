import { t } from "nsh/i18n";
import type { IconName } from "../../ui/icons";
import { threadOf } from "../../store/session";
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
  openPullRequest,
  openTerminalPane,
  openWorkbench,
  recentlyFocusedChats,
  toggleActiveKind,
  type WorkbenchPane,
} from "../../shared/panes";
import { appendDraftContext, draftContext, draftOf, setDraft, requestDraftFocus } from "../../shared/drafts";
import { sideScope } from "../thread/scope";
import type { SelectionRecord } from "./selection";
import { activeSelection } from "./selectionState";
import { shortcuts } from "../../shared/shortcuts";

export type LauncherKind = "changes" | "history" | "files" | "terminal" | "pr" | "linked" | "side";

export type LauncherEntry = { kind: LauncherKind; icon: IconName; label: () => string; key: string; shortcut?: string };

export const launcherEntries: LauncherEntry[] = [
  { kind: "changes", icon: "diff", label: () => t("workbench.diff"), key: "d", shortcut: shortcuts.changes },
  { kind: "history", icon: "commit", label: () => t("workbench.history"), key: "h" },
  { kind: "files", icon: "folder", label: () => t("workbench.files"), key: "f", shortcut: shortcuts.files },
  { kind: "terminal", icon: "terminal", label: () => t("workbench.terminal"), key: "t", shortcut: shortcuts.terminal },
  { kind: "pr", icon: "pull-request", label: () => t("workbench.pr"), key: "p" },
  { kind: "linked", icon: "pull-request", label: () => t("workbench.linked"), key: "l" },
  { kind: "side", icon: "chat", label: () => t("workbench.sideChat"), key: "s", shortcut: shortcuts.sideChat },
];

export const isSideChat = (thread: ThreadView | undefined) => thread?.creationSource === "sideChat";

export function launcherBlocked(kind: LauncherKind): string | null {
  const thread = currentThread();
  if (!thread) return t("workbench.launcher.noThread");
  if (kind === "pr" && !thread.pullRequests.length) return t("pr.noLink");
  if (kind === "side") {
    if (isSideChat(thread)) return t("workbench.launcher.sideInSide");
    if (!thread.hasActivity) return t("workbench.launcher.sideNeedsMessage");
  }
  return null;
}

async function newTerminal() {
  const thread = currentThread();
  if (!thread || launcherBlocked("terminal")) return;
  const summary = await openTerminal(thread.threadId, thread.envId);
  if (summary.error || !summary.terminalId) {
    report({ ok: false, code: summary.error ?? "internal" });
    return;
  }
  openTerminalPane(summary.terminalId);
}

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
    const sent = await sendMessage(thread.envId, threadId, text, false, context);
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
  if (kind === "pr" || kind === "linked") forgePage.set(null);
  if (kind === "changes" || kind === "files" || kind === "history" || kind === "linked") openWorkbench(kind);
  else if (kind === "terminal") void newTerminal();
  else if (kind === "side") void newSideChat();
  else if (kind === "pr") {
    const thread = currentThread();
    const pr = thread?.pullRequests[0];
    if (thread && pr) openPullRequest(thread, pr);
  }
}

export function toggleLauncherKind(kind: "terminal") {
  toggleActiveKind(kind, () => launch(kind));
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
  const existing = alwaysNew ? undefined : recentlyFocusedChats().find((pane) => {
    const thread = paneThread(pane);
    return thread?.envId === parent.envId && thread.parentThreadId === parent.threadId && isSideChat(thread);
  });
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
  if (!thread || !answer) return;
  const quoted = answer
    .split("\n")
    .map((line) => (line.length > 0 ? `> ${line}` : ">"))
    .join("\n");
  const draft = draftOf(thread);
  const lead = quoteLead(draft);
  setDraft(thread, `${draft}${lead}${t("sideChat.fromSideChat", { title })}\n${quoted}\n\n`);
}
