import { signal } from "nsh";
import { t } from "nsh/i18n";
import { agents, type ThreadView } from "../../store/client";
import { rollbackCheckpoint, type RollbackView } from "../../store/workbench";
import { showToast } from "../../ui/Toast";
import { askChoice } from "../shell/confirm";
import { failureText } from "../shell/failures";
import { setDraft } from "../shell/state";

const rewinding = signal<ReadonlySet<string>>(new Set());

export const isRewinding = (threadId: string) => rewinding().has(threadId);

export function canRewind(thread: ThreadView | undefined): boolean {
  return thread !== undefined && agents().find((agent) => agent.agentId === thread.agentId)?.capabilities.rollback === true;
}

export function rewindFailure(view: RollbackView): string {
  if (view.backup) return t("rewind.failure.stranded", { backup: view.backup });
  switch (view.reason) {
    case "rollbackTargetInvalid":
      return t("rewind.failure.target");
    case "activeProviderChanged":
      return t("rewind.failure.agentChanged");
    case "providerTurnUnavailable":
      return t("rewind.failure.turnUnavailable");
    case "sharedWorkspace":
      return t("rewind.failure.sharedWorkspace");
    case "unexpectedFailure":
      return t("rewind.failure.unexpected");
  }
  return view.error === "threadBusy" ? t("rewind.busy") : failureText(view.error);
}

function mark(threadId: string, active: boolean) {
  rewinding.update((current) => {
    const next = new Set(current);
    if (active) next.add(threadId);
    else next.delete(threadId);
    return next;
  });
}

export async function rewindTo(thread: ThreadView, turnId: string, preview: string): Promise<boolean> {
  if (!canRewind(thread)) {
    showToast(() => t("rewind.unsupported"));
    return false;
  }
  if (thread.busy) {
    showToast(() => t("rewind.busy"));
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
  const view = await rollbackCheckpoint(thread.threadId, turnId, choice === "secondary", thread.envId).catch(
    (): RollbackView => ({ prompt: null, reason: null, backup: null, error: "internal" }),
  );
  mark(thread.threadId, false);
  if (view.error) {
    showToast(() => rewindFailure(view));
    return false;
  }
  setDraft(thread.threadId, view.prompt ?? "");
  return true;
}
