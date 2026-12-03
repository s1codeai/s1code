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
import { ModelPicker } from "./ModelPicker";

export { permissionHint, permissionLabel, permissionModes } from "./permission";

function Dock() {
  const scope = ThreadScopeContext();
  const pending = () => approvalsFor(scope.threadId());
  const question = () => pendingQuestion(scope.itemIds().map((id) => scope.item(id)));
  return (
    <If when={pending()[0]} else={<If when={question()}>{(value) => <QuestionDock question={value()} />}</If>}>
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

export function Composer() {
  const scope = ThreadScopeContext();
  const agent = () => agents().find((a) => a.agentId === scope.thread()?.agentId);
  const sending = signal(false);
  const busy = () => scope.thread()?.busy ?? false;
  const draft = () => draftOf(scope.threadId());
  const send = async (text: string) => {
    if (sending() || !text.trim()) return;
    const threadId = scope.threadId();
    const side = scope === mainScope ? sideQuestion(text) : null;
    sending.set(true);
    try {
      if (side !== null) {
        if (await newSideChat(side)) setDraft(threadId, "");
        return;
      }
      const result = await scope.sendMessage(text);
      if (result.ok) setDraft(threadId, "");
      else report(result);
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
          disabled={!draft().trim() || sending()}
          onSend={(text) => void send(text)}
          onStop={() => reportAsync(scope.cancelRun())}
          picker={(open) => <ThreadPicker open={open} />}
        />
        <EnvBar root={rootOf(scope.thread())} project={workspaceName(projectOf(scope.thread()))} />
      </View>
    </View>
  );
}
