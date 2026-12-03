import { t } from "nsh/i18n";
import type { IconName } from "../../ui/icons";
import {
  allThreads,
  cancelRunFor,
  currentThread,
  deleteThread,
  sendMessageTo,
  type ThreadView,
} from "../../store/client";
import { terminalClose, terminalList, terminalSupported } from "../../store/terminal";
import { forkThread } from "../../store/workbench";
import { askChoice, askConfirm } from "../shell/confirm";
import { report } from "../shell/feedback";
import {
  closeWorkbenchPane,
  draftOf,
  setDraft,
  forgetPane,
  openSideChat,
  openTerminalPane,
  openWorkbench,
  toggleActiveKind,
  type WorkbenchPane,
} from "../shell/state";
import { openTerminal } from "./TerminalPanel";
import { sideScope } from "../thread/scope";

export type LauncherKind = "changes" | "files" | "terminal" | "pr" | "side";

export type LauncherEntry = { kind: LauncherKind; icon: IconName; label: () => string; key: string; shortcut?: string };

export const launcherEntries: LauncherEntry[] = [
  { kind: "changes", icon: "diff", label: () => t("workbench.diff"), key: "d", shortcut: "mod+shift+d" },
  { kind: "files", icon: "folder", label: () => t("workbench.files"), key: "f", shortcut: "mod+shift+f" },
  { kind: "terminal", icon: "terminal", label: () => t("workbench.terminal"), key: "t", shortcut: "mod+j" },
  { kind: "pr", icon: "pull-request", label: () => t("workbench.pr"), key: "p" },
  { kind: "side", icon: "chat", label: () => t("workbench.sideChat"), key: "s", shortcut: "mod+shift+s" },
];

export const isSideChat = (thread: ThreadView | undefined) => thread?.creationSource === "sideChat";

export function hasUserMessage(thread: ThreadView | undefined): boolean {
  return thread !== undefined && thread.updatedAt > thread.createdAt;
}

export function launcherBlocked(kind: LauncherKind): string | null {
  const thread = currentThread();
  if (!thread) return t("workbench.launcher.noThread");
  if (kind === "pr") return t("workbench.launcher.prLater");
  if (kind === "terminal" && !terminalSupported()) return t("workbench.launcher.terminalUnsupported");
  if (kind === "side") {
    if (isSideChat(thread)) return t("workbench.launcher.sideInSide");
    if (!hasUserMessage(thread)) return t("workbench.launcher.sideNeedsMessage");
  }
  return null;
}

export async function newTerminal() {
  const thread = currentThread();
  if (!thread || launcherBlocked("terminal")) return;
  const summary = await openTerminal(thread.threadId);
  if (summary.error || !summary.terminalId) {
    report({ ok: false, code: summary.error ?? "internal" });
    return;
  }
  openTerminalPane(summary.terminalId);
}

export async function newSideChat(question?: string): Promise<boolean> {
  const thread = currentThread();
  if (!thread || launcherBlocked("side")) return false;
  const result = await forkThread(thread.threadId, undefined, thread.envId);
  const threadId = result.id;
  if (!result.ok || !threadId) {
    report(result);
    return false;
  }
  openSideChat(threadId, thread.envId, thread.threadId);
  if (question && question.trim()) report(await sendMessageTo(thread.envId, threadId, question.trim()));
  return true;
}

export function launch(kind: LauncherKind) {
  if (launcherBlocked(kind)) return;
  if (kind === "changes" || kind === "files") openWorkbench(kind);
  else if (kind === "terminal") void newTerminal();
  else if (kind === "side") void newSideChat();
}

export function toggleLauncherKind(kind: "terminal") {
  toggleActiveKind(kind, () => launch(kind));
}

function threadOf(pane: Extract<WorkbenchPane, { kind: "chat" }>) {
  return allThreads().find((thread) => thread.threadId === pane.threadId && thread.envId === pane.envId);
}

export async function closePane(pane: WorkbenchPane) {
  if (pane.kind === "terminal") {
    const thread = currentThread();
    const summary = thread ? (await terminalList(thread.threadId)).terminals.find((entry) => entry.terminalId === pane.terminalId) : undefined;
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
    void terminalClose(pane.terminalId);
    return;
  }
  if (pane.kind === "chat") {
    const thread = threadOf(pane);
    if (thread && isSideChat(thread) && !hasUserMessage(thread)) {
      closeWorkbenchPane(pane.id);
      forgetPane(pane.id);
      void deleteThread(thread);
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
      if (choice === "accept") void cancelRunFor(thread.envId, thread.threadId);
    }
  }
  closeWorkbenchPane(pane.id);
}

export function sideQuestion(text: string): string | null {
  const match = /^\/(side|btw)(?:\s+([\s\S]*))?$/.exec(text.trim());
  if (!match) return null;
  return (match[2] ?? "").trim();
}

export function addToChat(reference: string) {
  const threadId = currentThread()?.threadId ?? null;
  if (!threadId) return;
  const draft = draftOf(threadId);
  const spacer = draft.length === 0 || draft.endsWith(" ") || draft.endsWith("\n") ? "" : " ";
  setDraft(threadId, `${draft}${spacer}${reference} `);
}

export function sideChatAnswer(): string {
  const answer = sideScope
    .itemIds()
    .map((id) => sideScope.item(id))
    .findLast((item) => item?.kind === "agentMsg" && item.text.trim().length > 0);
  return answer?.text.trim() ?? "";
}

export function bringToMainChat(title: string) {
  const threadId = currentThread()?.threadId ?? null;
  const answer = sideChatAnswer();
  if (!threadId || !answer) return;
  const quoted = answer
    .split("\n")
    .map((line) => (line.length > 0 ? `> ${line}` : ">"))
    .join("\n");
  const draft = draftOf(threadId);
  const lead = draft.length === 0 || draft.endsWith("\n\n") ? "" : draft.endsWith("\n") ? "\n" : "\n\n";
  setDraft(threadId, `${draft}${lead}${t("sideChat.fromSideChat", { title })}\n${quoted}\n\n`);
}
