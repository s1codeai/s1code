import { cleanup, computed, keymap, untracked, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { draftAttachments, draftOf, draftsChanged, setDraft, type AttachmentEdit } from "../../shared/drafts";
import { report } from "../../shared/feedback";
import { agentOf, canSend, projectOf } from "../../store/session";
import { Button } from "../../ui/Button";
import { Txt } from "../../ui/Txt";
import { scopedTestId, ThreadScopeContext } from "../thread/scope";
import { followUpFor, followUpPlaceholder, ThreadPicker } from "./Composer";
import { ComposerBar, type DraftReferences, type FollowUpAction, type SendAction } from "./ComposerBar";
import { pendingModel, type PickerPanel } from "./pickerState";
import type { FollowUp } from "../../store/types";

function InlineComposer(props: {
  name: "edit" | "queue";
  open: boolean;
  draft: string;
  placeholder: string;
  note: string;
  disabled: boolean;
  attachments?: boolean;
  draftKey?: string;
  followUp?: FollowUpAction;
  sendAction?: SendAction;
  references?: DraftReferences;
  sendID: string;
  model?: (panel: PickerPanel) => JSX.Element;
  onChange: (value: string, edit?: AttachmentEdit) => void;
  onSend: (text: string, mode?: FollowUp) => void;
  onClose: () => void;
}) {
  const scope = ThreadScopeContext();
  const id = (name: string) => scopedTestId(scope, `${props.name}-${name}`);
  const thread = scope.thread;
  const draft = computed<string>((previous: string | undefined) => props.open || previous === undefined ? props.draft : previous);
  keymap.bind("escape", () => { if (props.open) props.onClose(); }, { when: "always", overFocused: true });
  return (
    <View testID={id("composer")} class="w-full">
      <ComposerBar
        envId={thread()?.envId ?? scope.envId() ?? ""}
        autoFocus
        stacked
        project={projectOf(thread())}
        threadId={scope.threadId()}
        agentId={thread()?.agentId}
        inputID={id("input")}
        barID={id("bar")}
        plusID={id("plus")}
        sendID={scopedTestId(scope, props.sendID)}
        attachments={props.attachments === true}
        attachKey={props.draftKey}
        draftKey={props.draftKey}
        draft={draft()}
        onChange={props.onChange}
        placeholder={props.placeholder}
        followUp={props.followUp}
        sendAction={props.sendAction}
        references={props.references}
        disabled={props.disabled || !props.open}
        onSend={props.onSend}
        picker={(panel) => (
          <View class="min-w-0 shrink flex-row items-center gap-1">
            <If when={props.model}>
              {(model) => <View class="min-w-0 shrink">{model()(panel)}</View>}
            </If>
            <Button variant="ghost" size="small" label={t("common.cancel")} testID={id("cancel")} onPress={props.onClose} />
          </View>
        )}
        statusLeading={<Txt size="small" tone="4" lines={1}>{props.note}</Txt>}
        controlsBelow
      />
    </View>
  );
}

export function EditComposer(props: { open: boolean; draftKey: string; onClose: () => void }) {
  const scope = ThreadScopeContext();
  const draft = () => draftOf(props.draftKey);
  const thread = scope.thread;
  const hasImages = () => draftAttachments(props.draftKey).length > 0;
  const sendable = (text: string) => text.trim().length > 0 || hasImages();
  const reachable = () => {
    const current = thread();
    return !current || canSend(current.envId);
  };
  const attachments = () => {
    const current = thread();
    const next = pendingModel(current);
    return !!current && agentOf(next?.agentId ?? current.agentId, current.envId)?.capabilities.attachments === true;
  };
  const followUp = computed(() => followUpFor(thread(), false));
  const draftKey = untracked(() => props.draftKey);
  let abandoned = false;
  watch(() => props.open, (open) => { if (open) abandoned = false; });
  const cancel = () => {
    abandoned = true;
    props.onClose();
  };
  cleanup(() => {
    if (abandoned) setDraft(draftKey, "", { positions: [], removed: draftAttachments(draftKey).map(file => file.id) });
  });
  const deliver = task(async (text: string, mode?: FollowUp) => {
    const envId = scope.envId();
    const threadId = scope.threadId();
    if (!envId || !threadId) return;
    const result = scope.stageMessage({ envId, threadId }, text, { followUp: mode, selection: pendingModel(thread()), draftKey: props.draftKey });
    if (!result.ok) return report(result);
    draftsChanged();
    props.onClose();
  });
  return (
    <InlineComposer
      name="edit"
      sendID="edit-send"
      open={props.open}
      draftKey={props.draftKey}
      draft={draft()}
      attachments={attachments()}
      placeholder={followUpPlaceholder(followUp())}
      note={t("edit.sendsNew")}
      followUp={followUp()}
      disabled={!sendable(draft()) || deliver.busy() || !reachable()}
      model={(panel) => <ThreadPicker panel={panel} />}
      onChange={(value, edit) => setDraft(props.draftKey, value, edit)}
      onSend={(text, mode) => { if (sendable(text) && reachable()) void deliver(text, mode); }}
      onClose={cancel}
    />
  );
}

export function QueuedComposer(props: {
  open: boolean;
  draft: string;
  disabled: boolean;
  references: DraftReferences;
  onChange: (value: string) => void;
  onSave: () => void;
  onClose: () => void;
}) {
  return (
    <InlineComposer
      name="queue"
      sendID="queue-save"
      open={props.open}
      draft={props.draft}
      placeholder={t("queue.edit")}
      note={t("queue.keepsPlace")}
      sendAction={{ icon: "check", label: t("common.done") }}
      references={props.references}
      disabled={props.disabled}
      onChange={props.onChange}
      onSend={() => { if (!props.disabled) props.onSave(); }}
      onClose={props.onClose}
    />
  );
}
