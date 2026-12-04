import { Button } from "../../ui/Button";
import { cancelSetup, retrySetup, useLocalCheckout, restoreWorktree, type WorktreeRecovery } from "../../store/worktrees";
import { Txt } from "../../ui/Txt";
import { signal, View, type Signal } from "nsh";
import { t } from "nsh/i18n";
import {
  agents,
  approvalsFor,
  projectOf,
  rootOf,
  setThreadPlan,
  settings,
  threads,
  switchAgent,
} from "../../store/client";
import { workspaceName } from "../shell/names";
import { pendingQuestion } from "./questions";
import { QuestionDock } from "./QuestionDock";
import { report, reportAsync } from "../shell/feedback";
import { draftOf, setDraft } from "../shell/state";
import { mainScope, scopedTestId, ThreadScopeContext } from "../thread/scope";
import { launcherBlocked, newSideChat, sideQuestion } from "../workbench/actions";
import { ApprovalDock } from "./ApprovalDock";
import { EnvBar } from "./EnvBar";
import { supportedMode } from "./permission";
import { ComposerBar } from "./ComposerBar";
import { armFresh, disarmFresh, freshArm, isClearCommand } from "./fresh";
import { FreshSessionBanner } from "./FreshSessionBanner";
import { ModelPicker } from "./ModelPicker";

export { permissionHint, permissionLabel, permissionModes } from "./permission";

function pendingQuestionOf(scope: ReturnType<typeof ThreadScopeContext>) {
  return pendingQuestion(scope.itemIds().map((id) => scope.item(id)));
}

function freshAvailable(scope: ReturnType<typeof ThreadScopeContext>): boolean {
  return scope.itemIds().length > 0 && approvalsFor(scope.threadId()).length === 0 && pendingQuestionOf(scope) === undefined;
}

function Dock() {
  const scope = ThreadScopeContext();
  const pending = () => approvalsFor(scope.threadId());
  const question = () => pendingQuestionOf(scope);
  const fresh = () => freshArm(scope.threadId()) !== undefined;
  return (
    <If when={pending()[0]} else={<If when={question()} else={<If when={fresh()}><FreshSessionBanner /></If>}>{(value) => <QuestionDock question={value()} />}</If>}>
      {(approval) => <ApprovalDock approval={approval()} />}
    </If>
  );
}

function ThreadPicker(props: { open: Signal<boolean> }) {
  const scope = ThreadScopeContext();
  const thread = () => scope.thread();
  const parent = () => {
    const id = thread()?.parentThreadId;
    return id ? threads().find((candidate) => candidate.threadId === id) : undefined;
  };
  return (
    <ModelPicker
      open={props.open}
      catalog={agents()}
      testID={scopedTestId(scope, "agent-menu")}
      agentId={thread()?.agentId}
      model={thread()?.modelId ?? ""}
      effort={thread()?.effort ?? ""}
      permission={thread()?.permissionMode ?? "approvalRequired"}
      permissionCeiling={parent()?.permissionMode}
      agentLockReason={thread()?.parentThreadId ? t("agent.childLocked") : thread()?.busy ? t("agent.busyLocked") : undefined}
      switchingContext
      onChoose={(id, model, effort) => {
        const current = thread();
        const next = agents().find((candidate) => candidate.agentId === id);
        if (!current || !next) return;
        if (current.agentId === id) reportAsync(scope.updateModel(model, effort));
        else reportAsync(switchAgent(current, next, supportedMode(next.capabilities.permissionModes, current.permissionMode), model, effort));
      }}
      onPermission={(mode) => {
        if (mode !== thread()?.permissionMode) reportAsync(scope.updatePermission(mode));
      }}
    />
  );
}

function worktreeMessage(status: WorktreeRecovery): string {
  switch (status) {
    case "missing": return t("thread.worktreeUnavailable");
    case "restoring": return t("thread.worktreeRestoring");
    case "restorable": return t("thread.worktreeRestorable");
    case "branchInUse": return t("thread.worktreeBranchInUse");
    case "failed": return t("thread.worktreeRestoreFailed");
  }
}

export function Composer() {
  const scope = ThreadScopeContext();
  const agent = () => agents().find((a) => a.agentId === scope.thread()?.agentId);
  const sending = signal(false);
  const restoring = signal(false);
  const recovery = () => scope.thread()?.worktreeRecovery;
  const blocked = () => Boolean(recovery() && recovery() !== "restorable");
  const setup = () => scope.thread()?.worktreeSetup;
  const stopped = () => setup() === "cancelled" || setup() === "failed";
  const restore = async () => {
    const thread = scope.thread();
    if (!thread || restoring()) return;
    restoring.set(true);
    try {
      const outcome = await restoreWorktree(thread);
      if (!outcome.ok && outcome.code !== "worktreeUnavailable") report(outcome);
    } finally {
      restoring.set(false);
    }
  };
  const busy = () => scope.thread()?.busy ?? false;
  const draft = () => draftOf(scope.threadId());
  const send = async (text: string) => {
    if (sending() || setup() || blocked() || !text.trim()) return;
    const threadId = scope.threadId();
    const side = scope === mainScope ? sideQuestion(text) : null;
    sending.set(true);
    try {
      if (side !== null) {
        if (await newSideChat(side)) setDraft(threadId, "");
        return;
      }
      if (threadId && isClearCommand(text)) {
        if (freshAvailable(scope)) {
          armFresh(threadId);
          setDraft(threadId, "");
        }
        return;
      }
      const arm = freshArm(threadId);
      const result = await scope.sendMessage(text, arm !== undefined);
      if (result.ok) {
        setDraft(threadId, "");
        if (threadId && arm !== undefined) disarmFresh(threadId, arm);
      } else report(result);
    } catch {
      report({ ok: false });
    } finally {
      sending.set(false);
    }
  };
  const placeholder = () =>
    busy() ? (settings().followUp === "steer" && agent()?.capabilities.steer ? t("composer.steer") : t("composer.queue")) : t("composer.followUp");
  const id = (name: string) => scopedTestId(scope, name);
  return (
    <View testID={id("composer")} class="w-full self-center gap-2">
      <Dock />
      <If when={setup()}>
        {(stage) => <View class="flex-row flex-wrap items-center gap-2" testID={id("worktree-setup")}>
          <Txt tone="2" testID={id("worktree-setup-stage")}>{{
            fetchingBase: t("worktree.setup.fetching"),
            creating: t("new.worktree.creating"),
            naming: t("worktree.setup.naming"),
            cancelling: t("worktree.setup.cancelling"),
            cancelled: t("worktree.setup.cancelled"),
            failed: t("worktree.setup.failed"),
          }[stage()]}</Txt>
          <If when={stopped()} else={<Button testID={id("setup-cancel")} variant="outline" label={t("common.cancel")}
            disabled={stage() === "cancelling"} onPress={() => { const thread = scope.thread(); if (thread) reportAsync(cancelSetup(thread)); }} />}>
            <Button testID={id("setup-retry")} label={t("new.worktree.retry")} variant="outline" onPress={() => { const thread = scope.thread(); if (thread) reportAsync(retrySetup(thread)); }} />
            <Button testID={id("setup-local")} label={t("worktree.setup.local")} variant="outline" onPress={() => { const thread = scope.thread(); if (thread) reportAsync(useLocalCheckout(thread)); }} />
          </If>
        </View>}
      </If>
      <If when={!setup() && recovery()}>
        {(status) => <View class="flex-row flex-wrap items-center gap-2">
          <Txt testID={id("worktree-removed")} tone="warning" shrink>{worktreeMessage(status())}</Txt>
          <If when={status() === "failed" || status() === "branchInUse"}>
            <Button
              testID={id("worktree-restore")}
              label={t("thread.restoreWorktree")}
              variant="outline"
              busy={restoring()}
              disabled={restoring() || busy()}
              onPress={() => void restore()}
            />
          </If>
        </View>}
      </If>
      <View class="w-full gap-1">
        <ComposerBar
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
          attachments={agent()?.capabilities.attachments === true}
          draft={draft()}
          onChange={(value) => setDraft(scope.threadId(), value)}
          placeholder={placeholder()}
          busy={busy()}
          disabled={!draft().trim() || sending() || !!setup() || blocked()}
          onSend={(text) => void send(text)}
          onStop={() => reportAsync(scope.cancelRun())}
          picker={(open) => <ThreadPicker open={open} />}
        />
        <EnvBar root={rootOf(scope.thread())} project={workspaceName(projectOf(scope.thread()))} />
      </View>
    </View>
  );
}
