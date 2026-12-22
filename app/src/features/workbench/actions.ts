import { batch, signal } from "nsh";
import { t } from "nsh/i18n";
import type { IconName } from "../../ui/icons";
import { agentOf, allThreads, isOnline, threadFamilies, threadKey, threadOf } from "../../store/session";
import { cancelRun, composerDrafts, discardUnusedSide, isDelivering, stageInitialMessage } from "../../store/threads";
import { currentThread, forgePage } from "../../store/selection";
import type { ThreadRef, ThreadView } from "../../store/types";
import { openTerminal, pendingTerminalInput, terminalClose, terminalList } from "../../store/terminal";
import { forkThread } from "../../store/workbench";
import { askChoice, askConfirm } from "../../shared/confirm";
import { failureText } from "../../shared/failures";
import { inBackground, report, reportAsync } from "../../shared/feedback";
import { pressedSlot } from "../../ui/failure";
import {
  activeWorkbenchPane,
  removePanes,
  forgetPane,
  openSideChat,
  openThreadPullRequests,
  sideChatPane,
  startWorkbenchPane,
  terminalPane,
  openWorkbench,
  recentlyFocusedChats,
  recentPaneIds,
  selectWorkbenchPane,
  workbenchPanes,
  hideWorkbench,
  workbenchOwner,
  type WorkbenchPane,
} from "../../shared/panes";
import { appendDraftContext, draftAttachments, draftOf, draftsChanged, setDraft, requestDraftFocus, threadDraftKey } from "../../shared/drafts";
import { sideScope } from "../thread/scope";
import { stageTexts, worktreeMessages } from "../thread/WorktreeSetup";
import type { SelectionRecord } from "./selection";
import { activeSelection } from "./selectionState";
import { shortcuts } from "../../shared/shortcuts";
import { nativeBrowser } from "../../store/browser";
import { browserBlocked, closeBrowsers, newBrowser } from "./browser/state";
import { crewRows } from "./crew";

export type LauncherKind = "changes" | "history" | "files" | "terminal" | "browser" | "pr" | "linked" | "crew" | "side";

export type LauncherEntry = { kind: LauncherKind; icon: IconName; label: () => string; key: string; shortcut?: string };

const entries: LauncherEntry[] = [
  { kind: "changes", icon: "diff", label: () => t("workbench.diff"), key: "d", shortcut: shortcuts.changes },
  { kind: "history", icon: "commit", label: () => t("workbench.history"), key: "h" },
  { kind: "files", icon: "folder", label: () => t("workbench.files"), key: "f", shortcut: shortcuts.files },
  { kind: "terminal", icon: "terminal", label: () => t("workbench.terminal"), key: "t", shortcut: shortcuts.terminal },
  { kind: "browser", icon: "web", label: () => t("browser.title"), key: "b" },
  { kind: "pr", icon: "pull-request", label: () => t("workbench.pr"), key: "p" },
  { kind: "linked", icon: "pull-request", label: () => t("workbench.linked"), key: "l" },
  { kind: "crew", icon: "subagents", label: () => t("tools.crew"), key: "c" },
  { kind: "side", icon: "chat", label: () => t("workbench.sideChat"), key: "s", shortcut: shortcuts.sideChat },
];

export const isSideChat = (thread: ThreadView | undefined) => thread?.creationSource === "sideChat";

export function launcherEntries() {
  return entries.filter((entry) => (entry.kind !== "browser" || nativeBrowser) && (entry.kind !== "crew" || launcherBlocked(entry.kind) === null));
}

export const launcherKeys = () => Object.fromEntries(launcherEntries().map((entry) => [entry.key, () => launch(entry.kind)]));

function workspaceBlocked(thread: ThreadView) {
  if (!isOnline(thread.envId)) return t("failure.disconnected");
  if (thread.archived) return t("crew.archived");
  if (thread.worktreeSetup) return stageTexts[thread.worktreeSetup]();
  if (thread.worktreeRecovery) return worktreeMessages[thread.worktreeRecovery]();
  if (thread.worktreeRemoved) return t("thread.worktreeUnavailable");
  return null;
}

const startingSideChats = signal(new Set<string>());
const startingSideChat = (thread: ThreadView) => startingSideChats().has(threadKey(thread));

export function sideChatBlocked(thread: ThreadView) {
  if (startingSideChat(thread)) return t("new.worktree.creatingThread");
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
  if (kind === "browser") return thread.archived ? t("crew.archived") : browserBlocked(thread);
  if (kind === "terminal") return workspaceBlocked(thread);
  return null;
}

const unusedSide = "Could not remove an unused side chat";
const closingTerminals = new Set<string>();

async function launchTerminal(thread: ThreadView, mode: "recent" | "new" | Extract<WorkbenchPane, { kind: "terminal" }>) {
  const owner = threadKey(thread);
  if (owner !== workbenchOwner() || launcherBlocked("terminal")) return;
  const slot = pressedSlot();
  if (mode === "recent") {
    const recent = recentPaneIds().find((id) => workbenchPanes().some((pane) => pane.kind === "terminal" && pane.id === id));
    if (recent) return selectWorkbenchPane(recent);
  }
  const input = pendingTerminalInput(thread.envId);
  const previous = typeof mode === "string" ? undefined : mode;
  const opening = startWorkbenchPane(owner, { kind: "terminal", terminalId: null, write: input.write }, previous?.id);
  const attach = (id: string) => {
    if (!opening.finish(terminalPane(id))) return false;
    const sent = input.flush(id);
    if (sent) inBackground("Could not send the terminal its first input", sent);
    return true;
  };
  if (mode === "recent") {
    const list = await terminalList(thread.threadId, thread.envId);
    if (!opening.present()) return;
    if (list.error) {
      opening.finish();
      return report({ ok: false, code: list.error }, failureText, slot);
    }
    const target = list.terminals.findLast((entry) => entry.threadId === thread.threadId && entry.exited == null && !closingTerminals.has(terminalKey(thread.envId, entry.terminalId)));
    if (target) {
      attach(target.terminalId);
      return;
    }
  }
  const summary = await openTerminal(thread.threadId, thread.envId);
  if (summary.error || !summary.terminalId) {
    if (opening.finish(previous)) report({ ok: false, code: summary.error ?? "internal" }, failureText, slot);
    return;
  }
  if (!attach(summary.terminalId)) inBackground("Could not close an unused terminal", terminalClose(summary.terminalId, thread.envId));
}

export const openRecentTerminal = (thread: ThreadView) => launchTerminal(thread, "recent");

export function reopenTerminal() {
  const thread = currentThread();
  const pane = activeWorkbenchPane();
  if (thread && pane?.kind === "terminal" && pane.terminalId) void launchTerminal(thread, pane);
}

function sideChatOf(thread: ThreadView | undefined, parent: ThreadView) {
  return thread?.envId === parent.envId && thread.parentThreadId === parent.threadId && isSideChat(thread) && !thread.archived;
}

export function sideChats(parent: ThreadView | undefined) {
  if (!parent || isSideChat(parent)) return [];
  return threadFamilies(allThreads()).children(parent).filter(thread => sideChatOf(thread, parent)).sort((a, b) => b.updatedAt - a.updatedAt);
}

function recentSideChat(parent: ThreadView, includeClosed: boolean) {
  if (isSideChat(parent)) return undefined;
  const recent = recentlyFocusedChats().map(paneThread).find((thread) => sideChatOf(thread, parent));
  if (recent || !includeClosed) return recent;
  return sideChats(parent)[0];
}

const openingSideChat = () => workbenchPanes().find((pane) => pane.kind === "chat" && pane.threadId === null);
export const canOpenSideChat = (thread: ThreadView) => !!openingSideChat() || sideChatBlocked(thread) === null || !!recentSideChat(thread, true);

export async function openRecentSideChat(thread: ThreadView) {
  if (threadKey(thread) !== workbenchOwner()) return;
  const pending = openingSideChat();
  if (pending) return selectWorkbenchPane(pending.id);
  const recent = recentSideChat(thread, true);
  if (recent) openSideChat(recent.threadId, recent.envId, thread.threadId);
  else await newSideChat();
}

export async function createSideChat(thread: ThreadView): Promise<string | undefined> {
  const key = threadKey(thread);
  if (startingSideChat(thread)) return;
  startingSideChats.update((current) => new Set(current).add(key));
  const slot = pressedSlot();
  try {
    const result = await forkThread(thread);
    if (!result.ok || !result.id) {
      report(result, failureText, slot);
      return undefined;
    }
    return result.id;
  } finally {
    startingSideChats.update((current) => {
      const next = new Set(current);
      next.delete(key);
      return next;
    });
  }
}

async function startSideChat(thread: ThreadView, intent: "draft" | "question" = "draft"): Promise<string | undefined> {
  const owner = threadKey(thread);
  const envId = thread.envId;
  const draftKey = composerDrafts.key(envId, `side-draft-${thread.threadId}`);
  const opening = startWorkbenchPane(owner, { kind: "chat", envId, threadId: null, draftKey, focus: intent === "draft" });
  const threadId = await createSideChat(thread);
  if (!threadId) {
    if (!opening.finish()) setDraft(draftKey, "");
    return;
  }
  const target = { envId, threadId };
  if (!opening.present() && intent === "draft") {
    setDraft(draftKey, "");
    const side = threadOf(threadId, envId);
    if (side && emptySideChat(side) && threadKey(side) !== workbenchOwner()) inBackground(unusedSide, discardUnusedSide(side));
    return;
  }
  batch(() => {
    const draft = draftOf(draftKey);
    if (draft) {
      const existing = draftOf(target);
      setDraft(target, existing ? `${existing}\n${draft}` : draft);
      setDraft(draftKey, "");
    }
    opening.finish(sideChatPane(threadId, envId));
  });
  return threadId;
}

export async function newSideChat() {
  const thread = currentThread();
  if (thread && !launcherBlocked("side")) await startSideChat(thread);
}

let questions = 0;

export async function askInSideChat(question: string) {
  const thread = currentThread();
  const blocked = launcherBlocked("side");
  const key = threadDraftKey(thread);
  if (!thread || !key || blocked) return report({ ok: false }, () => blocked ?? t("workbench.launcher.noThread"));
  const silent = !question && draftAttachments(key).length === 0;
  const held = `side-${++questions}`;
  const taken = composerDrafts.launch(thread.envId, key, held);
  if (!taken.ok) return report(taken);
  const slot = pressedSlot();
  draftsChanged();
  let asked = false;
  try {
    const threadId = await startSideChat(thread, silent ? "draft" : "question");
    if (!threadId) return;
    const staged = silent ? { ok: true } : stageInitialMessage({ envId: thread.envId, threadId }, held, question);
    report(staged, failureText, slot);
    asked = staged.ok;
  } finally {
    if (asked) composerDrafts.finishLaunch(held);
    else composerDrafts.rejoinLaunch(held);
    draftsChanged();
  }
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
  else if (kind === "terminal") void launchTerminal(thread, "new");
  else if (kind === "browser") void newBrowser(thread);
  else if (kind === "side") void newSideChat();
  else if (kind === "pr") openThreadPullRequests(thread);
}

export function toggleLauncherKind(kind: "terminal") {
  const thread = currentThread();
  if (activeWorkbenchPane()?.kind === kind) hideWorkbench();
  else if (thread) void openRecentTerminal(thread);
}

export function paneThread(pane: Extract<WorkbenchPane, { kind: "chat" }>) {
  return pane.threadId ? threadOf(pane.threadId, pane.envId) : undefined;
}

function emptySideChat(thread: ThreadView) {
  return isSideChat(thread) && !thread.hasActivity && !thread.busy && !isDelivering(thread);
}

export function discardEmptySideChat(thread: ThreadView): boolean {
  if (!emptySideChat(thread) || draftOf(thread).trim() || draftAttachments(threadDraftKey(thread)).length) return false;
  setDraft(thread, "");
  inBackground(unusedSide, discardUnusedSide(thread));
  return true;
}

const terminalKey = (envId: string, id: string) => `${envId}/${id}`;

async function releaseTerminals(thread: ThreadRef, panes: Extract<WorkbenchPane, { kind: "terminal" }>[], restore: (pane: WorkbenchPane) => void) {
  const { envId, threadId } = thread;
  const terminals = panes.flatMap((pane) => pane.terminalId ? [{ pane, id: pane.terminalId }] : []);
  if (!terminals.length) return;
  for (const { id } of terminals) closingTerminals.add(terminalKey(envId, id));
  const slot = pressedSlot();
  try {
    const list = await terminalList(threadId, envId);
    if (list.error) {
      for (const { pane } of terminals) restore(pane);
      return report({ ok: false, code: list.error }, failureText, slot);
    }
    const closing: Promise<void>[] = [];
    for (const { pane, id } of terminals) {
      const summary = list.terminals.find((entry) => entry.terminalId === id);
      if (summary?.process && summary.exited == null) {
        const ok = threadKey(thread) === workbenchOwner() && await askConfirm({
          title: t("terminal.closeTitle"),
          target: { icon: "terminal", name: summary.process },
          body: t("terminal.closeBody"),
          action: t("terminal.closeAction"),
          destructive: true,
        });
        if (!ok) {
          restore(pane);
          continue;
        }
      }
      closing.push(terminalClose(id, envId).then((result) => {
        if (result.ok || result.code === "notFound") return;
        restore(pane);
        report(result, failureText, slot);
      }));
    }
    await Promise.all(closing);
  } finally {
    for (const { id } of terminals) closingTerminals.delete(terminalKey(envId, id));
  }
}

async function closePanes(targets: WorkbenchPane[]) {
  const thread = currentThread();
  const owner = workbenchOwner();
  const stop: ThreadView[] = [];
  const chats = targets.flatMap((pane) => pane.kind === "chat" ? [pane] : []);
  for (const pane of chats) {
    const side = paneThread(pane);
    if (!side?.busy) continue;
    const choice = await askChoice({
      title: t("sideChat.closeTitle"),
      target: { icon: "chat", name: side.title || t("sideChat.untitled") },
      body: t("sideChat.closeBody"),
      action: t("sideChat.stopAndClose"),
      secondary: t("sideChat.keepRunning"),
    });
    if (choice === "cancel" || workbenchOwner() !== owner) return;
    if (choice === "accept") stop.push(side);
  }
  const browsers = targets.flatMap((pane) => pane.kind === "browser" ? [pane] : []);
  if (browsers.length && !await closeBrowsers(browsers)) return;
  if (owner !== workbenchOwner()) return;
  const restore = removePanes(new Set(targets.map((pane) => pane.id)));
  if (!restore) return;
  for (const side of stop) void reportAsync(cancelRun(side.envId, side.threadId));
  for (const pane of chats) {
    const side = paneThread(pane);
    if (!side || !emptySideChat(side)) continue;
    forgetPane(pane.id);
    setDraft(side, "");
    inBackground(unusedSide, discardUnusedSide(side));
  }
  if (thread) await releaseTerminals(thread, targets.flatMap((pane) => pane.kind === "terminal" ? [pane] : []), restore);
}

export const closePane = (pane: WorkbenchPane) => closePanes([pane]);

export function closePaneGroup(kind: "others" | "right" | "all", anchor: string) {
  const panes = workbenchPanes();
  const index = panes.findIndex((pane) => pane.id === anchor);
  if (index < 0) return;
  const targets = kind === "right" ? panes.slice(index + 1) : panes.filter((pane) => kind === "all" || pane.id !== anchor);
  return closePanes(targets);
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

export async function sideChatTarget(alwaysNew = false): Promise<ThreadRef | undefined> {
  const parent = currentThread();
  if (!parent || launcherBlocked("side")) return;
  const existing = alwaysNew ? undefined : recentSideChat(parent, false);
  const threadId = existing?.threadId ?? await startSideChat(parent);
  if (!threadId) return;
  if (existing) openSideChat(threadId, parent.envId, parent.threadId);
  return { envId: parent.envId, threadId };
}

export async function addToSideChat(record: SelectionRecord, alwaysNew = false) {
  const target = await sideChatTarget(alwaysNew);
  if (target) addSelection(target, record);
}

export function sideChatAnswer(): string {
  const { ids, item } = sideScope.rowItems();
  for (let index = ids.length - 1; index >= 0; index--) {
    const id = ids[index];
    if (!id || item(id)?.kind !== "agentMsg") continue;
    const answer = sideScope.item(id)?.text.trim();
    if (answer) return answer;
  }
  return "";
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
