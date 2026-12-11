import { ComposerUpdateStatus } from "../updates/SettingsUpdates";
import { Button } from "../../ui/Button";
import { restoreWorktree } from "../../store/worktrees";
import { threadModel } from "../../store/models";
import type { ActionResult, ModelSelectionView, WorktreeRecovery } from "../../store/types";
import { Txt } from "../../ui/Txt";
import { computed, signal, View, type Signal } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { projectFollowUp } from "../../store/settings";
import { agentsIn, approvalsFor, isOnline, projectOf, threads, agentOf } from "../../store/session";
import { EnvironmentNotice } from "../../shared/EnvironmentNotice";
import { resolveApproval, setThreadPlan, switchAgent } from "../../store/threads";
import { pendingQuestion } from "./questions";
import { QuestionDock } from "./QuestionDock";
import { report, reportAsync } from "../../shared/feedback";
import { draftAttachments, draftOf, draftsChanged, setDraft, threadDraftKey } from "../../shared/drafts";
import { mainScope, scopedTestId, ThreadScopeContext } from "../thread/scope";
import { launcherBlocked, newSideChat, sideQuestion } from "../workbench/actions";
import { ApprovalDock } from "./ApprovalDock";
import { ContextRing } from "./ContextRing";
import { supportedMode } from "./permission";
import { ComposerBar } from "./ComposerBar";
import { armFresh, disarmFresh, freshArm, isClearCommand } from "./fresh";
import { FreshSessionBanner } from "./FreshSessionBanner";
import { ModelPicker } from "./ModelPicker";
import { BranchDrift, BranchStatus } from "../workbench/BranchPicker";

export { permissionHint, permissionLabel, permissionModes } from "./permission";

const REQUEST_SWAP_DELAY_MS = 500;

function pendingQuestionOf(scope: ReturnType<typeof ThreadScopeContext>) {
  return pendingQuestion(scope.itemIds().map((id) => scope.item(id)));
}

function freshAvailable(scope: ReturnType<typeof ThreadScopeContext>): boolean {
  return scope.itemIds().length > 0 && approvalsFor(scope.threadId()).length === 0 && pendingQuestionOf(scope) === undefined;
}

function Dock() {
  const scope = ThreadScopeContext();
  const approvals = computed(() => approvalsFor(scope.threadId()).slice(0, 1));
  const questions = computed(() => {
    const question = approvals().length === 0 && pendingQuestionOf(scope);
    return question ? [question] : [];
  });
  const currentId = computed(() => approvals()[0]?.requestId ?? questions()[0]?.requestId);
  const readyId = signal<string>();
  const activation = pending();
  watch(currentId, (id) => {
    if (readyId() === undefined && !activation.waiting()) {
      readyId.set(id);
      return;
    }
    readyId.set(undefined);
    activation.after(REQUEST_SWAP_DELAY_MS, () => readyId.set(id));
  });
  const decision = task((run: () => Promise<ActionResult>) => reportAsync(run()));
  const locked = (id: string) => currentId() !== id || readyId() !== id || decision.busy();
  const submit = (id: string, run: () => Promise<ActionResult>) => {
    if (!locked(id)) void decision(run);
  };
  return (
    <>
      <Each of={approvals()} key={(approval) => approval.requestId}>
        {(approval) => <ApprovalDock
          approval={approval()}
          disabled={locked(approval().requestId)}
          onDecide={(choice) => submit(approval().requestId, () => resolveApproval(approval(), choice))}
        />}
      </Each>
      <Each of={questions()} key={(question) => question.requestId}>
        {(question) => <QuestionDock
          question={question()}
          disabled={locked(question().requestId)}
          onSubmit={(answers) => submit(question().requestId, () => scope.answerQuestion(question().requestId, answers))}
        />}
      </Each>
      <If when={!currentId() && freshArm(scope.threadId()) !== undefined}><FreshSessionBanner /></If>
    </>
  );
}

function ThreadPicker(props: { open: Signal<boolean>; lift: () => number }) {
  const scope = ThreadScopeContext();
  const thread = () => scope.thread();
  const parent = () => {
    const id = thread()?.parentThreadId;
    return id ? threads().find((candidate) => candidate.threadId === id) : undefined;
  };
  const selection = () => {
    const current = thread();
    return current ? threadModel(current) : undefined;
  };
  const choose = (choice: ModelSelectionView) => {
    const current = thread();
    const next = current && agentOf(choice.agentId, current.envId);
    if (!current || !next) return;
    if (current.agentId === choice.agentId) reportAsync(scope.updateModel(choice));
    else reportAsync(switchAgent(current, next, supportedMode(next.capabilities.permissionModes, current.permissionMode), choice));
  };
  const lockReason = () => {
    if (thread()?.parentThreadId) return t("agent.childLocked");
    return thread()?.busy ? t("agent.busyLocked") : undefined;
  };
  return (
    <ModelPicker
      open={props.open}
      offset={props.lift()}
      envId={thread()?.envId ?? ""}
      catalog={agentsIn(thread()?.envId ?? "")}
      testID={scopedTestId(scope, "agent-menu")}
      agentTestID={scopedTestId(scope, "agent")}
      selection={selection()}
      permission={thread()?.permissionMode ?? "approvalRequired"}
      permissionCeiling={parent()?.permissionMode}
      agentLockReason={lockReason()}
      switchingContext
      onChoose={choose}
      onPermission={(mode) => {
        if (mode !== thread()?.permissionMode) reportAsync(scope.updatePermission(mode));
      }}
    />
  );
}

const worktreeMessages: Record<WorktreeRecovery, () => string> = {
  missing: () => t("thread.worktreeUnavailable"),
  restoring: () => t("thread.worktreeRestoring"),
  restorable: () => t("thread.worktreeRestorable"),
  branchInUse: () => t("thread.worktreeBranchInUse"),
  failed: () => t("thread.worktreeRestoreFailed"),
};

export function Composer() {
  const scope = ThreadScopeContext();
  const agent = () => {
    const thread = scope.thread();
    return thread && agentOf(thread.agentId, thread.envId);
  };
  const reachable = () => {
    const thread = scope.thread();
    return !thread || isOnline(thread.envId);
  };
  const recovery = () => scope.thread()?.worktreeRecovery;
  const blocked = () => Boolean(recovery() && recovery() !== "restorable");
  const setup = () => scope.thread()?.worktreeSetup;
  const restore = task(async () => {
    const thread = scope.thread();
    if (!thread) return;
    const outcome = await restoreWorktree(thread);
    if (!outcome.ok && outcome.code !== "worktreeUnavailable") report(outcome);
  });
  const busy = () => scope.thread()?.busy ?? false;
  const draftTarget = () => {
    const threadId = scope.threadId();
    const envId = scope.envId();
    return threadId && envId ? { envId, threadId } : null;
  };
  const draft = () => draftOf(draftTarget());
  const attachments = () => agent()?.capabilities.attachments === true;
  const hasImages = () => draftAttachments(threadDraftKey(draftTarget())).length > 0;
  const sendable = (text: string) => text.trim().length > 0 || hasImages();
  const deliver = task(async (text: string) => {
    const threadId = scope.threadId();
    const target = draftTarget();
    const side = scope === mainScope ? sideQuestion(text) : null;
    try {
      if (side !== null) {
        if (await newSideChat(side) && draftOf(target) === text) setDraft(target, "");
        return;
      }
      if (threadId && isClearCommand(text)) {
        if (freshAvailable(scope)) {
          armFresh(threadId);
          setDraft(target, "");
        }
        return;
      }
      const arm = freshArm(threadId);
      const result = await scope.sendMessage(text, arm !== undefined);
      if (result.ok) {
        if (draftOf(target) === text) setDraft(target, "");
        else draftsChanged();
        if (threadId && arm !== undefined) disarmFresh(threadId, arm);
      } else report(result);
    } catch {
      report({ ok: false });
    }
  });
  const send = (text: string) => {
    if (!setup() && !blocked() && reachable() && sendable(text)) void deliver(text);
  };
  const placeholder = () => {
    if (!busy()) return t("composer.followUp");
    const thread = scope.thread();
    return thread && agent()?.capabilities.steer && projectFollowUp(thread) === "steer"
      ? t("composer.steer") : t("composer.queue");
  };
  const id = (name: string) => scopedTestId(scope, name);
  return (
    <View testID={id("composer")} class="w-full self-center gap-2">
      <Dock />
      <If when={scope.thread()}>
        {(thread) => <>
          <ComposerUpdateStatus envId={thread().envId} testID={id("composer-update-status")} />
          <EnvironmentNotice envId={thread().envId} testID={id("env-notice")} />
        </>}
      </If>
      <If when={setup() ? undefined : recovery()}>
        {(status) => <View class="flex-row flex-wrap items-center gap-2">
          <Txt testID={id("worktree-removed")} tone="warning" shrink>{worktreeMessages[status()]()}</Txt>
          <If when={status() === "failed" || status() === "branchInUse"}>
            <Button
              testID={id("worktree-restore")}
              label={t("thread.restoreWorktree")}
              variant="outline"
              busy={restore.busy()}
              disabled={restore.busy() || busy()}
              onPress={() => void restore()}
            />
          </If>
        </View>}
      </If>
      <If when={scope.thread()}>
        {(thread) => <BranchDrift thread={thread()} draft={draft()} />}
      </If>
      <View class="w-full">
        <ComposerBar
          envId={scope.thread()?.envId ?? scope.envId() ?? ""}
          project={projectOf(scope.thread())}
          threadId={scope.threadId()}
          agentId={scope.thread()?.agentId}
          planID={id("plan-mode")}
          plan={agent()?.capabilities.plan && !scope.thread()?.parentThreadId ? {
            active: scope.thread()?.interactionMode === "plan",
            onChange: (plan) => {
              const thread = scope.thread();
              if (thread) reportAsync(setThreadPlan(thread, plan));
            },
          } : undefined}
          sideCommand={scope === mainScope && launcherBlocked("side") === null}
          onClear={freshAvailable(scope) ? () => {
            const threadId = scope.threadId();
            if (threadId) armFresh(threadId);
          } : undefined}
          inputID={id("composer-input")}
          barID={id("composer-bar")}
          plusID={id("plus-menu")}
          sendID={id("send")}
          stopID={id("stop")}
          attachments={attachments()}
          attachKey={threadDraftKey(draftTarget())}
          draft={draft()}
          onChange={(value) => setDraft(draftTarget(), value)}
          placeholder={placeholder()}
          busy={busy()}
          disabled={!sendable(draft()) || deliver.busy() || !!setup() || blocked() || !reachable()}
          onSend={send}
          onStop={() => reportAsync(scope.cancelRun())}
          picker={(open, lift) => <ThreadPicker open={open} lift={lift} />}
          accessory={<ContextRing />}
          statusLeading={
            <If when={scope.thread()?.branchPickerAvailable ? scope.thread() : null}>
              {(thread) => <BranchStatus thread={thread()} testID={id("composer-branch-picker")} />}
            </If>
          }
          controlsBelow
          controlsID={id("composer-controls")}
        />
      </View>
    </View>
  );
}
