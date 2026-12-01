import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import {
  agents,
  approvalsFor,
  cancelRun,
  currentThread,
  currentThreadId,
  currentTurns,
  item,
  currentItemIds,
  projectOf,
  sendMessage,
  settings,
  updateModel,
  updatePermission,
} from "../../store/client";
import { Chip } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Input } from "../../ui/Input";
import { composerStyle } from "../../ui/layout";
import { Menu, MenuItem } from "../../ui/Menu";
import { Tip } from "../../ui/Tip";
import { showToast } from "../../ui/Toast";
import { Txt } from "../../ui/Txt";
import { draftOf, openWorkbench, setDraft } from "../shell/state";
import { failureText } from "../shell/failures";
import { effortsFor } from "../settings/common";
import { prefs } from "../settings/prefs";
import { DiffCounts } from "../thread/FileList";
import { fileChanges } from "../thread/rows";
import { ApprovalDock } from "./ApprovalDock";
import { EnvBar } from "./EnvBar";
import { ModelPicker } from "./ModelPicker";

export { permissionHint, permissionLabel, permissionModes } from "./permission";

export function report(result: { ok: boolean; code?: string | null }) {
  if (!result.ok) showToast(() => failureText(result.code));
}

export function reportAsync(pending: Promise<{ ok: boolean; code?: string | null }>) {
  pending.then(report).catch(() => showToast(() => failureText(null)));
}

function Dock() {
  const pending = () => approvalsFor(currentThreadId());
  const changes = () => fileChanges(currentItemIds().map((id) => item(id)).filter((value) => value !== undefined));
  const totals = () => changes().reduce((sum, file) => ({ added: sum.added + file.added, removed: sum.removed + file.removed }), { added: 0, removed: 0 });
  return (
    <If
      when={pending()[0]}
      else={
        <If when={changes().length > 0}>
          <View class="flex-row flex-wrap gap-1.5">
            <Chip accessibilityLabel={t("chip.changes")} onPress={() => openWorkbench("changes", changes()[0]?.path)} testID="chip-changes">
              <Txt>{t("chip.changes")}</Txt>
              <DiffCounts added={totals().added} removed={totals().removed} />
            </Chip>
          </View>
        </If>
      }
    >
      {(approval) => <ApprovalDock approval={approval()} />}
    </If>
  );
}

export function PlusButton(props: { testID: string }) {
  return (
    <Menu
      testID={props.testID}
      label={t("composer.add")}
      placement="top"
      trigger={
        <View
          testID={props.testID}
          class="group size-6 shrink-0 items-center justify-center rounded-full bg-surface-3 transition-colors duration-100 hover:bg-surface-4 aria-expanded:bg-surface-4"
        >
          <Icon name="plus" size={14} tone="3" hoverTone="2" />
        </View>
      }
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
      onModel={(model, effort) => {
        const allowed = effortsFor(agent(), model);
        reportAsync(updateModel(model, effort && allowed.includes(effort) ? effort : ""));
      }}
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
    <View testID="composer" class="w-full self-center gap-1.5" style={composerStyle()}>
      <Dock />
      <View class="w-full flex-row items-end gap-1 rounded-[21px] border border-line-1 bg-raised px-2 py-2">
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
      </View>
      <EnvBar root={projectOf(currentThread())?.workspaceRoot} />
    </View>
  );
}
