import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import {
  agents,
  approvalsFor,
  cancelRun,
  currentThread,
  currentThreadId,
  currentTurns,
  projectOf,
  sendMessage,
  settings,
  updateModel,
  updatePermission,
} from "../../store/client";
import { Frame } from "../../ui/Frame";
import { IconButton } from "../../ui/IconButton";
import { Input } from "../../ui/Input";
import { composerStyle } from "../../ui/layout";
import { Menu, MenuIconTrigger, MenuItem } from "../../ui/Menu";
import { Tip } from "../../ui/Tip";
import { report, reportAsync } from "../shell/feedback";
import { draftOf, setDraft } from "../shell/state";
import { clampEffort } from "../settings/common";
import { prefs } from "../settings/prefs";
import { ApprovalDock } from "./ApprovalDock";
import { EnvBar } from "./EnvBar";
import { ModelPicker } from "./ModelPicker";

export { permissionHint, permissionLabel, permissionModes } from "./permission";

function Dock() {
  const pending = () => approvalsFor(currentThreadId());
  return <If when={pending()[0]}>{(approval) => <ApprovalDock approval={approval()} />}</If>;
}

export function PlusButton(props: { testID: string }) {
  return (
    <Menu
      testID={props.testID}
      label={t("composer.add")}
      placement="top"
      trigger={<MenuIconTrigger icon="plus" size={24} iconSize={14} variant="round" testID={props.testID} />}
    >
      <MenuItem label={t("composer.addFiles")} disabled />
      <MenuItem label={t("composer.referenceFile")} disabled />
    </Menu>
  );
}

export function SendButton(props: { busy: boolean; disabled: boolean; testID: string; onSend: () => void; onStop?: () => void }) {
  return (
    <If
      when={props.busy}
      else={
        <IconButton
          icon="arrow-up"
          variant="solid"
          size={24}
          iconSize={14}
          label={t("composer.send")}
          tooltip={<Tip label={t("composer.send")} shortcut={prefs().sendKey === "mod-enter" ? "mod+enter" : "enter"} placement="top" />}
          disabled={props.disabled}
          onPress={props.onSend}
          testID={props.testID}
        />
      }
    >
      <IconButton icon="stop" variant="solid" size={24} iconSize={14} label={t("composer.stop")} onPress={() => props.onStop?.()} testID="stop" />
    </If>
  );
}

function ThreadPicker() {
  const thread = () => currentThread();
  const agent = () => agents().find((candidate) => candidate.agentId === thread()?.agentId);
  return (
    <ModelPicker
      testID="agent-menu"
      agentId={thread()?.agentId}
      model={thread()?.modelId ?? ""}
      effort={thread()?.effort ?? ""}
      permission={thread()?.permissionMode ?? "approval-required"}
      agentLocked
      onModel={(model, effort) => reportAsync(updateModel(model, clampEffort(agent(), model, effort)))}
      onPermission={(mode) => {
        if (mode !== thread()?.permissionMode) reportAsync(updatePermission(mode));
      }}
    />
  );
}

export function Composer() {
  const composing = signal(false);
  const sending = signal(false);
  const busy = () => {
    const status = currentThread()?.status;
    const running = currentTurns().some((turn) => turn.endedAt == null);
    return running && (status === "running" || status === "waiting_approval");
  };
  const draft = () => draftOf(currentThreadId());
  const send = async () => {
    if (composing() || sending()) return;
    const text = draft();
    const threadId = currentThreadId();
    if (!text.trim()) return;
    sending.set(true);
    try {
      const result = await sendMessage(text);
      if (result.ok) setDraft(threadId, "");
      else report(result);
    } catch {
      report({ ok: false });
    } finally {
      sending.set(false);
    }
  };
  return (
    <View testID="composer" class="w-full self-center gap-0.5" style={composerStyle()}>
      <Dock />
      <Frame kind="composer">
        <PlusButton testID="plus-menu" />
        <Input
          testID="composer-input"
          value={draft()}
          placeholder={busy() ? (settings().followUp === "steer" ? t("composer.steer") : t("composer.queue")) : t("composer.followUp")}
          sendKey={prefs().sendKey}
          onChange={(value) => setDraft(currentThreadId(), value)}
          onSubmit={() => void send()}
          onComposingChange={(active) => composing.set(active)}
        />
        <ThreadPicker />
        <SendButton busy={busy()} disabled={!draft().trim() || sending()} testID="send" onSend={() => void send()} onStop={() => reportAsync(cancelRun())} />
      </Frame>
      <EnvBar root={projectOf(currentThread())?.workspaceRoot} project={projectOf(currentThread())?.name} />
    </View>
  );
}
