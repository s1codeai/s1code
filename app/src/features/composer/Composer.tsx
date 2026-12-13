import { ComposerUpdateStatus } from "../updates/SettingsUpdates";
import { Button } from "../../ui/Button";
import { restoreWorktree } from "../../store/worktrees";
import { threadModel } from "../../store/models";
import type { ActionResult, FollowUp, ModelSelectionView } from "../../store/types";
import { Notice, NoticeSlot } from "../../ui/Notice";
import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { projectFollowUp } from "../../store/settings";
import { agentsIn, approvalsFor, isOnline, projectOf, threads, agentOf } from "../../store/session";
import { EnvironmentNotice } from "../../shared/EnvironmentNotice";
import { resolveApproval, setThreadPlan, switchAgent } from "../../store/threads";
import { pendingQuestion } from "./questions";
import { QueuedMessages } from "./QueuedMessages";
import { QuestionDock } from "./QuestionDock";
import { report, reportAsync } from "../../shared/feedback";
import { hideWorkbench } from "../../shared/panes";
import { draftAttachments, draftOf, draftsChanged, setDraft, threadDraftKey } from "../../shared/drafts";
import { mainScope, scopedTestId, ThreadScopeContext } from "../thread/scope";
import { worktreeMessages } from "../thread/WorktreeSetup";
import { launcherBlocked, newSideChat, sideQuestion } from "../workbench/actions";
import { ApprovalDock } from "./ApprovalDock";
import { ContextRing } from "./ContextRing";
import { supportedMode } from "./permission";
import { ComposerBar } from "./ComposerBar";
import type { PopoverAnchor } from "../../ui/Popover";
import { armFresh, disarmFresh, freshArm, isClearCommand } from "./fresh";
import { FreshSessionBanner } from "./FreshSessionBanner";
import { ModelPicker, type PickerPanel } from "./ModelPicker";
import { BranchDrift, BranchStatus } from "../workbench/BranchPicker";

export { permissionHint, permissionLabel, permissionModes } from "./permission";

const REQUEST_SWAP_DELAY_MS = 500;

function pendingQuestionOf(scope: ReturnType<typeof ThreadScopeContext>) {
  return pendingQuestion(scope.itemIds().map((id) => scope.item(id)));
}

function freshAvailable(scope: ReturnType<typeof ThreadScopeContext>): boolean {
  return scope.itemIds().length > 0 && approvalsFor(scope.threadId(), scope.envId()).length === 0 && pendingQuestionOf(scope) === undefined;
}

function Dock() {
  const scope = ThreadScopeContext();
  const approvals = computed(() => approvalsFor(scope.threadId(), scope.envId()).slice(0, 1));
  const mainApproval = () => scope.role === "main" ? approvals()[0] : undefined;
  const sideApproval = () => scope.role === "side" ? approvals()[0] : undefined;
  const questions = computed(() => {
    const question = approvals().length === 0 && pendingQuestionOf(scope);
    return question ? [question] : [];
  });
  const currentId = computed(() => mainApproval()?.requestId ?? questions()[0]?.requestId);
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
  const locked = (id: string) => {
    const current = scope.thread();
    if (!current || current.archived || !isOnline(current.envId)) return true;
    if (questions()[0] && current.pendingRequestId !== id) return true;
    return currentId() !== id || readyId() !== id || decision.busy();
  };
  const submit = (id: string, run: () => Promise<ActionResult>) => {
    if (!locked(id)) void decision(run);
  };
  return (
    <>
      <NoticeSlot when={sideApproval()} identity={scope.threadId()}>
        {() => <Notice glyph="warning" title={t("crew.showApprovals")} onPress={hideWorkbench} testID="side-review-in-main" />}
      </NoticeSlot>
      <NoticeSlot when={mainApproval()} identity={scope.threadId()} swap={mainApproval()?.requestId}>
        {(approval) => (
          <Each of={[approval()]} key={(entry) => entry.requestId}>
            {(entry) => <ApprovalDock
              approval={entry()}
              disabled={locked(entry().requestId)}
              onDecide={(choice) => submit(entry().requestId, () => resolveApproval(entry(), choice))}
            />}
          </Each>
        )}
      </NoticeSlot>
      <NoticeSlot when={questions()[0]} identity={scope.threadId()} swap={questions()[0]?.requestId}>
        {(question) => (
          <Each of={[question()]} key={(entry) => entry.requestId}>
            {(entry) => <QuestionDock
              question={entry()}
              disabled={locked(entry().requestId)}
              onSubmit={(answers) => submit(entry().requestId, () => scope.answerQuestion(entry().requestId, answers))}
            />}
          </Each>
        )}
      </NoticeSlot>
      <NoticeSlot when={!currentId() && freshArm(scope.threadId()) !== undefined} identity={scope.threadId()}>
        {() => <FreshSessionBanner />}
      </NoticeSlot>
    </>
  );
}

function ThreadPicker(props: { panel: PickerPanel; anchor: () => PopoverAnchor }) {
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
      panel={props.panel}
      composerAnchor={props.anchor()}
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
  const deliver = task(async (text: string, followUp?: FollowUp) => {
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
      const result = await scope.sendMessage(text, arm !== undefined, followUp);
      if (result.ok) {
        if (draftOf(target) === text) setDraft(target, "");
        else draftsChanged();
        if (threadId && arm !== undefined) disarmFresh(threadId, arm);
      } else report(result);
    } catch {
      report({ ok: false });
    }
  });
  const send = (text: string, followUp?: FollowUp) => {
    if (!setup() && !blocked() && reachable() && sendable(text)) void deliver(text, followUp);
  };
  const followUp = computed(() => {
    const thread = scope.thread();
    if (!thread?.busy || isClearCommand(draft()) || (scope === mainScope && sideQuestion(draft()) !== null)) return undefined;
    const canSteer = agent()?.capabilities.steer === true && freshArm(thread.threadId) === undefined;
    const mode: FollowUp = canSteer ? projectFollowUp(thread) : "queue";
    return { mode, canSteer };
  });
  const placeholder = () => {
    const action = followUp();
    if (!action) return t("composer.followUp");
    return action.mode === "steer" ? t("composer.steer") : t("composer.queue");
  };
  const id = (name: string) => scopedTestId(scope, name);
  return (
    <View testID={id("composer")} class="w-full self-center">
      <QueuedMessages />
      <Dock />
      <ComposerUpdateStatus envId={scope.thread()?.envId} identity={scope.threadId()} testID={id("composer-update-status")} />
      <EnvironmentNotice envId={scope.thread()?.envId} identity={scope.threadId()} testID={id("env-notice")} />
      <NoticeSlot when={setup() ? undefined : recovery()} identity={scope.threadId()}>
        {(status) => (
          <Notice
            glyph="warning"
            title={worktreeMessages[status()]()}
            testID={id("worktree-removed")}
            actions={status() === "failed" || status() === "branchInUse" ? (
              <Button
                testID={id("worktree-restore")}
                label={t("thread.restoreWorktree")}
                busy={restore.busy()}
                disabled={restore.busy() || busy()}
                onPress={() => void restore()}
              />
            ) : undefined}
          />
        )}
      </NoticeSlot>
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
          delegate={scope === mainScope && !scope.thread()?.parentThreadId && !scope.thread()?.archived && !setup() && !recovery() && reachable()}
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
          followUp={followUp()}
          showStop={busy() && !sendable(draft())}
          disabled={!sendable(draft()) || deliver.busy() || !!setup() || blocked() || !reachable()}
          onSend={send}
          onStop={() => reportAsync(scope.cancelRun())}
          picker={(panel, anchor) => <ThreadPicker panel={panel} anchor={anchor} />}
          accessory={(lift) => <ContextRing lift={lift} />}
          statusLeading={(anchor) => (
            <If when={scope.thread()}>
              {(thread) => <BranchStatus thread={thread()} main={scope === mainScope} composerAnchor={anchor()} testID={id("composer-branch-picker")} />}
            </If>
          )}
          controlsBelow
          controlsID={id("composer-controls")}
        />
      </View>
    </View>
  );
}
