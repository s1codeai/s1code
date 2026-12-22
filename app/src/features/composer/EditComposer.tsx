import { computed, keymap, View } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../lib/reactive";
import { draftAttachments, draftOf, draftsChanged, setDraft } from "../../shared/drafts";
import { report } from "../../shared/feedback";
import { agentOf, canSend, projectOf } from "../../store/session";
import { Button } from "../../ui/Button";
import { Txt } from "../../ui/Txt";
import { scopedTestId, ThreadScopeContext } from "../thread/scope";
import { followUpFor, followUpPlaceholder, ThreadPicker } from "./Composer";
import { ComposerBar } from "./ComposerBar";
import { pendingModel } from "./pickerState";
import type { FollowUp } from "../../store/types";

export function EditComposer(props: { draftKey: string; onClose: () => void }) {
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
  const close = () => {
    setDraft(props.draftKey, "", { positions: [], removed: draftAttachments(props.draftKey).map(file => file.id) });
    props.onClose();
  };
  const deliver = task(async (text: string, mode?: FollowUp) => {
    const envId = scope.envId();
    const threadId = scope.threadId();
    if (!envId || !threadId) return;
    const result = scope.stageMessage({ envId, threadId }, text, { followUp: mode, selection: pendingModel(thread()), draftKey: props.draftKey });
    if (!result.ok) return report(result);
    draftsChanged();
    props.onClose();
  });
  keymap.bind("escape", close, { when: "always", overFocused: true });
  const id = (name: string) => scopedTestId(scope, name);
  return (
    <View testID={id("edit-composer")} class="w-full">
      <ComposerBar
        envId={thread()?.envId ?? scope.envId() ?? ""}
        autoFocus
        project={projectOf(thread())}
        threadId={scope.threadId()}
        agentId={thread()?.agentId}
        inputID={id("edit-input")}
        barID={id("edit-bar")}
        plusID={id("edit-plus")}
        sendID={id("edit-send")}
        attachments={attachments()}
        attachKey={props.draftKey}
        draftKey={props.draftKey}
        draft={draft()}
        onChange={(value, edit) => setDraft(props.draftKey, value, edit)}
        placeholder={followUpPlaceholder(followUp())}
        followUp={followUp()}
        disabled={!sendable(draft()) || deliver.busy() || !reachable()}
        onSend={(text, mode) => { if (sendable(text) && reachable()) void deliver(text, mode); }}
        picker={(panel) => (
          <View class="min-w-0 shrink flex-row items-center gap-1">
            <View class="min-w-0 shrink">
              <ThreadPicker panel={panel} />
            </View>
            <Button variant="ghost" size="small" label={t("common.cancel")} testID={id("edit-cancel")} onPress={close} />
          </View>
        )}
        statusLeading={<Txt size="small" tone="4" lines={1}>{t("edit.sendsNew")}</Txt>}
        controlsBelow
      />
    </View>
  );
}
