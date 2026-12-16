import { ComposerUpdateStatus } from "../updates/SettingsUpdates";
import { Button } from "../../ui/Button";
import { restoreWorktree } from "../../store/worktrees";
import { threadModel } from "../../store/models";
import type { ActionResult, FollowUp, ModelSelectionView } from "../../store/types";
import { Notice, NoticeSlot } from "../../ui/Notice";
import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { sustained, task, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { projectFollowUp } from "../../store/settings";
import { agentsIn, approvalsFor, canSend, isOnline, projectOf, threads, agentOf } from "../../store/session";
import { EnvironmentNotice } from "../../shared/EnvironmentNotice";
import { stageMessage, resolveApproval, setThreadPlan, switchAgent } from "../../store/threads";
import { carryIntoDraft, dropFlow, flowKey, pendingQuestion } from "./questions";
import { createQuestionFlow } from "./questionFlow";
import { QueuedMessages } from "./QueuedMessages";
import { QuestionActions, QuestionDock } from "./QuestionDock";
import { report, reportAsync } from "../../shared/feedback";
import { agentName } from "../../shared/names";
import { hideWorkbench } from "../../shared/panes";
import { draftAttachments, draftOf, draftsChanged, setDraft, threadDraftKey } from "../../shared/drafts";
import { ROUTINE_DELAY_MS } from "../thread/DeliveryLine";
import { mainScope, scopedTestId, ThreadScopeContext } from "../thread/scope";
import { worktreeMessages } from "../thread/WorktreeSetup";
import { askInSideChat, launcherBlocked, sideQuestion, startingSideChat } from "../workbench/actions";
import { ApprovalDock } from "./ApprovalDock";
import { pendingSecret, SecretDock } from "./SecretDock";
import { supportedMode } from "./permission";
import { ComposerBar } from "./ComposerBar";
import { armFresh, disarmFresh, freshArm, isClearCommand } from "./fresh";
import { FreshSessionBanner } from "./FreshSessionBanner";
import { ModelPicker, type PickerPanel } from "./ModelPicker";
import { BranchDrift, BranchStatus } from "../workbench/BranchPicker";

export { permissionHint, permissionLabel, permissionModes } from "./permission";

const REQUEST_SWAP_DELAY_MS = 500;

type Scope = ReturnType<typeof ThreadScopeContext>;

function createRequests(scope: Scope) {
  const approvals = computed(() => approvalsFor(scope.threadId(), scope.envId()).slice(0, 1));
  const mainApproval = () => scope.role === "main" ? approvals()[0] : undefined;
  const sideApproval = () => scope.role === "side" ? approvals()[0] : undefined;
  const question = computed(() => approvals().length === 0 ? pendingQuestion(scope.itemIds().map(scope.itemForRowLayout)) : undefined);
  const secret = computed(() => (approvals().length === 0 && !question() ? pendingSecret(scope.itemIds().map(scope.itemForRowLayout)) : undefined));
  const freshAvailable = computed(() => scope.itemIds().length > 0 && approvals().length === 0 && question() === undefined && secret() === undefined);
  const currentId = computed(() => mainApproval()?.requestId ?? question()?.requestId ?? secret()?.itemId);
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
    if (question() && current.pendingRequestId !== id) return true;
    return currentId() !== id || readyId() !== id || decision.busy();
  };
  const submit = (id: string, run: () => Promise<ActionResult>) => {
    if (!locked(id)) void decision(run);
  };
  const questionKey = computed(() => {
    const entry = question();
    const envId = scope.envId();
    const threadId = scope.threadId();
    return entry && envId && threadId ? flowKey(envId, threadId, entry.requestId) : undefined;
  });
  const questionLocked = () => {
    const entry = question();
    return !entry || locked(entry.requestId);
  };
  const flow = createQuestionFlow({
    item: question,
    key: questionKey,
    locked: questionLocked,
    busy: decision.busy,
    onSubmit: (key, answers) => {
      const entry = question();
      if (!entry) return;
      submit(entry.requestId, async () => {
        const result = await scope.answerQuestion(entry.requestId, answers);
        if (result.ok) dropFlow(key);
        return result;
      });
    },
    onDisplace: (text) => {
      const envId = scope.envId();
      const threadId = scope.threadId();
      const target = envId && threadId ? { envId, threadId } : null;
      if (target) setDraft(target, carryIntoDraft(draftOf(target), text));
    },
  });
  return { mainApproval, sideApproval, question, secret, currentId, locked, submit, flow, questionLocked, freshAvailable };
}

type Requests = ReturnType<typeof createRequests>;

function Dock(props: { requests: Requests }) {
  const scope = ThreadScopeContext();
  const requests = props.requests;
  const agent = () => {
    const thread = scope.thread();
    return thread ? agentName(thread.agentId, thread.envId) : "";
  };
  return (
    <>
      <NoticeSlot when={requests.sideApproval()} identity={scope.threadId()}>
        {() => <Notice glyph="warning" title={t("crew.showApprovals")} onPress={hideWorkbench} testID="side-review-in-main" />}
      </NoticeSlot>
      <NoticeSlot when={requests.mainApproval()} identity={scope.threadId()} swap={requests.mainApproval()?.requestId}>
        {(approval) => (
          <Each of={[approval()]} key={(entry) => entry.requestId}>
            {(entry) => <ApprovalDock
              approval={entry()}
              disabled={requests.locked(entry().requestId)}
              onDecide={(choice) => requests.submit(entry().requestId, () => resolveApproval(entry(), choice))}
            />}
          </Each>
        )}
      </NoticeSlot>
      <NoticeSlot when={requests.question()} identity={scope.threadId()} swap={requests.question()?.requestId}>
        {(question) => (
          <Each of={[question()]} key={(entry) => entry.requestId}>
            {() => <QuestionDock flow={requests.flow} agent={agent()} disabled={requests.questionLocked()} />}
          </Each>
        )}
      </NoticeSlot>
      <NoticeSlot when={requests.secret()} identity={scope.threadId()} swap={requests.secret()?.itemId}>
        {(secret) => (
          <Each of={[secret()]} key={(entry) => entry.itemId}>
            {(entry) => (
              <If when={entry().secret}>
                {(card) => (
                  <SecretDock
                    item={entry()}
                    card={card()}
                    disabled={requests.locked(entry().itemId)}
                    onSave={(values) => scope.answerSecret(entry().itemId, values)}
                    onDecline={() => scope.declineSecret(entry().itemId)}
                  />
                )}
              </If>
            )}
          </Each>
        )}
      </NoticeSlot>
      <NoticeSlot when={!requests.currentId() && freshArm(scope.threadId()) !== undefined} identity={scope.threadId()}>
        {() => <FreshSessionBanner />}
      </NoticeSlot>
    </>
  );
}

function ThreadPicker(props: { panel: PickerPanel }) {
  const scope = ThreadScopeContext();
  const thread = () => scope.thread();
  const parent = () => {
    const id = thread()?.parentThreadId;
    return id ? threads().find((candidate) => candidate.threadId === id && candidate.envId === scope.envId()) : undefined;
  };
  const selection = () => {
    const current = thread();
    return current ? threadModel(current) : undefined;
  };
  const choose = (choice: ModelSelectionView) => {
    const current = thread();
    const next = current && agentOf(choice.agentId, current.envId);
    if (!current || !next) return;
    if (current.agentId === choice.agentId) return reportAsync(scope.updateModel(choice));
    return reportAsync(switchAgent(current, next, supportedMode(next.capabilities.permissionModes, current.permissionMode), choice));
  };
  const lockReason = () => {
    if (thread()?.parentThreadId) return t("agent.childLocked");
    return thread()?.busy ? t("agent.busyLocked") : undefined;
  };
  return (
    <ModelPicker
      panel={props.panel}
      owner={scope.threadId() ?? undefined}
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
  const requests = createRequests(scope);
  const answering = () => requests.flow.active() !== undefined;
  const agent = () => {
    const thread = scope.thread();
    return thread && agentOf(thread.agentId, thread.envId);
  };
  const reachable = () => {
    const thread = scope.thread();
    return !thread || canSend(thread.envId);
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
        void askInSideChat(side).catch(() => report({ ok: false }));
        return;
      }
      if (threadId && isClearCommand(text)) {
        if (requests.freshAvailable()) {
          armFresh(threadId);
          setDraft(target, "");
        }
        return;
      }
      const arm = freshArm(threadId);
      if (!target) return;
      const result = stageMessage(target, text, { freshContext: arm !== undefined, followUp });
      if (!result.ok) return report(result);
      draftsChanged();
      if (threadId && arm !== undefined) disarmFresh(threadId, arm);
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
  const openingSideChat = sustained(() => startingSideChat(scope.thread()), ROUTINE_DELAY_MS);
  const changingSettings = sustained(() => scope.thread()?.configuring === true, ROUTINE_DELAY_MS);
  const id = (name: string) => scopedTestId(scope, name);
  return (
    <View testID={id("composer")} class="w-full self-center">
      <QueuedMessages />
      <NoticeSlot when={openingSideChat()} identity={scope.threadId()}>
        {() => <Notice glyph="spin" title={t("new.worktree.creatingThread")} testID={id("side-launch-stage")} />}
      </NoticeSlot>
      <NoticeSlot when={changingSettings()} identity={scope.threadId()}>
        {() => <Notice glyph="spin" title={t("delivery.configuring")} testID={id("configuring")} />}
      </NoticeSlot>
      <Dock requests={requests} />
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
          onClear={requests.freshAvailable() ? () => {
            const threadId = scope.threadId();
            if (threadId) armFresh(threadId);
          } : undefined}
          inputID={id("composer-input")}
          barID={id("composer-bar")}
          plusID={id("plus-menu")}
          sendID={id("send")}
          stopID={id("stop")}
          attachments={attachments() && !answering()}
          attachKey={answering() ? null : threadDraftKey(draftTarget())}
          draft={answering() ? requests.flow.draft().custom : draft()}
          onChange={(value, edit) => (answering() ? requests.flow.type(value) : setDraft(draftTarget(), value, edit))}
          placeholder={answering() ? requests.flow.placeholder() : placeholder()}
          followUp={answering() ? undefined : followUp()}
          showStop={busy() && !sendable(draft())}
          disabled={answering() ? requests.questionLocked() : !sendable(draft()) || deliver.busy() || !!setup() || blocked() || !reachable()}
          onSend={(text, mode) => (answering() ? requests.flow.advance() : send(text, mode))}
          actions={answering() ? () => (
            <QuestionActions
              flow={requests.flow}
              disabled={requests.questionLocked()}
              stop={busy() ? { testID: id("stop"), onPress: () => reportAsync(scope.cancelRun()) } : undefined}
            />
          ) : undefined}
          onStop={() => reportAsync(scope.cancelRun())}
          picker={(panel) => <ThreadPicker panel={panel} />}
          statusLeading={
            <If when={scope.thread()}>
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
