import { signal } from "nsh";
import { toggled } from "../../lib/collections";
import { t } from "nsh/i18n";
import { agentOf } from "../../store/session";
import type { RollbackReason, RollbackView, ThreadView } from "../../store/types";
import { rollbackCheckpoint } from "../../store/workbench";
import { showToast } from "../../ui/Toast";
import { askChoice } from "../../shared/confirm";
import { failureText } from "../../shared/failures";
import { draftsChanged } from "../../shared/drafts";

const rewinding = signal<ReadonlySet<string>>(new Set());

export const isRewinding = (threadId: string) => rewinding().has(threadId);

export function canRewind(thread: ThreadView | undefined): boolean {
  return thread !== undefined && agentOf(thread.agentId, thread.envId)?.capabilities.rollback === true;
}

const reasonTexts: Record<RollbackReason, () => string> = {
  rollbackTargetInvalid: () => t("rewind.failure.target"),
  activeProviderChanged: () => t("rewind.failure.agentChanged"),
  providerTurnUnavailable: () => t("rewind.failure.turnUnavailable"),
  sharedWorkspace: () => t("rewind.failure.sharedWorkspace"),
  unexpectedFailure: () => t("rewind.failure.unexpected"),
};

function rewindFailure(view: RollbackView): string {
  if (view.backup) return t("rewind.failure.stranded", { backup: view.backup });
  if (view.reason) return reasonTexts[view.reason]();
  return view.error === "threadBusy" ? t("rewind.busy") : failureText(view.error);
}

function mark(threadId: string, active: boolean) {
  rewinding.update((current) => toggled(current, threadId, active));
}

export async function rewindTo(thread: ThreadView, turnId: string, preview: string): Promise<boolean> {
  if (!canRewind(thread)) {
    showToast(() => t("rewind.unsupported"), { tone: "error" });
    return false;
  }
  if (thread.busy) {
    showToast(() => t("rewind.busy"), { tone: "error" });
    return false;
  }
  if (isRewinding(thread.threadId)) return false;
  const isolated = thread.worktreePath != null;
  const choice = await askChoice({
    title: t("rewind.title"),
    target: { icon: "chat", name: preview.split("\n")[0] ?? "" },
    body: isolated ? t("rewind.bodyIsolated") : t("rewind.body"),
    action: t("rewind.keep"),
    secondary: isolated ? t("rewind.revertFiles") : undefined,
  });
  if (choice === "cancel") return false;
  mark(thread.threadId, true);
  const view = await rollbackCheckpoint(thread, turnId, choice === "secondary").catch(
    (): RollbackView => ({ prompt: null, reason: null, backup: null, error: "internal" }),
  );
  mark(thread.threadId, false);
  if (view.error) {
    showToast(() => rewindFailure(view), { tone: "error" });
    return false;
  }
  draftsChanged();
  return true;
}
