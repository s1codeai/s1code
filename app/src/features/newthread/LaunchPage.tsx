import { computed, Scroll, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { sustained } from "../../lib/reactive";
import { agentOf, agentsIn } from "../../store/session";
import type { Launch, LaunchMessage } from "../../store/launches";
import { draftAttachments, draftOf, setDraft } from "../../shared/drafts";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { report } from "../../shared/feedback";
import { threadTitle } from "../../shared/names";
import { Button } from "../../ui/Button";
import { chatColumn } from "../../ui/appearance";
import { corner } from "../../ui/control";
import { readingGutter } from "../../ui/layout";
import { MessageText } from "../../ui/MessageText";
import { TitleLabel } from "../../ui/TitleBar";
import { MessageAttachments } from "../composer/Attachments";
import { ComposerBar } from "../composer/ComposerBar";
import { ModelPicker } from "../composer/ModelPicker";
import { PlaceLabel } from "../composer/PlaceLabel";
import { messageParts, rowAttachments } from "../thread/Bubble";
import { ROUTINE_DELAY_MS } from "../thread/DeliveryLine";
import { MessageSlot, MessageStatus, StageText } from "../thread/MessageStatus";
import { openLink } from "../thread/open";
import { webLinks } from "../thread/WebLinks";
import { advanceLaunch, isReturnable, launchStage, queueLaunch, reopenLaunch, typingElsewhere } from "./launch";
import { LaunchFailure } from "./LaunchFailure";
import { scrollbarTheme } from "../../ui/scrollbar";

export function LaunchTitle(props: { launch: Launch; width: number }) {
  return (
    <>
      <TitleLabel testID="launch-title" text={threadTitle(props.launch)} />
      <EnvIndicator envId={props.launch.choice.envId} labeled={props.width > 760} tip />
    </>
  );
}

export function LaunchComposer(props: { launch: Launch; autoFocus?: boolean; statusLeading?: JSX.Element }) {
  const choice = () => props.launch.choice;
  const ignore = () => undefined;
  const id = () => props.launch.id;
  const ready = () => draftOf(id()).trim().length > 0 || draftAttachments(id()).length > 0;
  return (
    <If when={!props.launch.problem}>
      <ComposerBar
        settingsLocked
        autoFocus={props.autoFocus ?? !typingElsewhere()}
        disabled={!ready()}
        followUp={ready() ? { mode: "queue", canSteer: false } : undefined}
        controlsBelow
        statusLeading={props.statusLeading ?? <PlaceLabel testID="launch-place" envId={choice().envId} name={props.launch.target} scratch={choice().projectId === null} />}
        envId={choice().envId}
        agentId={choice().agentId}
        plan={choice().plan ? { active: true, onChange: ignore } : undefined}
        inputID="launch-input"
        barID="launch-composer-bar"
        plusID="launch-plus-menu"
        sendID="launch-send"
        attachments={agentOf(choice().agentId, choice().envId)?.capabilities.attachments === true}
        attachKey={id()}
        draft={draftOf(id())}
        placeholder={t("composer.followUp")}
        onChange={(text, edit) => setDraft(id(), text, edit)}
        onSend={() => queueLaunch(id())}
        picker={(panel) => (
          <View class="min-w-0 shrink pointer-events-none" accessibilityState={{ disabled: true }}>
            <ModelPicker
              panel={panel}
              catalog={agentsIn(choice().envId)}
              envId={choice().envId}
              testID="launch-agent-menu"
              agentTestID="launch-agent"
              selection={choice().selection}
              permission={choice().permission}
              onChoose={ignore}
              onPermission={ignore}
            />
          </View>
        )}
      />
    </If>
  );
}

function LaunchBubble(props: { value: LaunchMessage; envId: string; prefix: string; children?: JSX.Element }) {
  const parts = computed(() => messageParts(props.value.message, props.envId, props.value.selectionContext, undefined, props.value.files));
  const media = computed(() => rowAttachments(parts(), props.value.files));
  return (
    <View class="w-full items-end">
      <View class="max-w-[86%] items-end gap-1">
        <If when={media().length > 0}>
          <MessageAttachments envId={props.envId} threadId="" attachments={media()} testID={`${props.prefix}-attachments`} />
        </If>
        <If when={props.value.message.trim().length > 0}>
          <View class={`max-w-full bg-bubble px-3 py-2 ${corner.bubble}`} testID={`${props.prefix}-bubble`}>
            <MessageText parts={parts()} hostLinks={webLinks()} onLinkPress={openLink} testID={`${props.prefix}-bubble-text`} />
          </View>
        </If>
      </View>
      <MessageSlot>{props.children}</MessageSlot>
    </View>
  );
}

export function LaunchPage(props: { launch: Launch; inset?: number }) {
  const choice = () => props.launch.choice;
  const slow = sustained(() => !props.launch.problem && !props.launch.waiting, ROUTINE_DELAY_MS, () => props.launch.startedAt);
  const local = () => ({ workspace: { ...choice().workspace, startFromOrigin: false } });
  const edit = () => {
    if (!reopenLaunch(props.launch.id)) report({ ok: false, code: "draftOccupied" });
  };
  const restore = (small: boolean) => (
    <If when={isReturnable(props.launch)}>
      <Button size={small ? "small" : undefined} label={t("delivery.restore")} onPress={edit} />
    </If>
  );
  const provisioning = () => !props.launch.waiting && choice().workspace.mode === "worktree";
  return (
    <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 flex-1" contentStyle={{ paddingRight: props.inset ?? 0 }} testID="launch-preview">
      <View class={`w-full self-center gap-2 pt-4 ${readingGutter}`} style={{ maxWidth: chatColumn() }}>
        <LaunchBubble value={props.launch} envId={choice().envId} prefix="launch">
          <If when={!props.launch.problem && (props.launch.waiting || slow())}>
            <MessageStatus actions={provisioning() || isReturnable(props.launch)}>
              <StageText live={!props.launch.waiting} text={launchStage(props.launch)} testID="new-launch-stage" />
              {restore(true)}
              <If when={provisioning()}>
                <Button size="small" label={t("common.cancel")} disabled />
              </If>
            </MessageStatus>
          </If>
        </LaunchBubble>
        <Each of={props.launch.queued}>
          {(message) => <LaunchBubble value={message()} envId={choice().envId} prefix="launch-followup" />}
        </Each>
        <If when={props.launch.problem}>
          {(problem) => (
            <LaunchFailure
              problem={problem()}
              onRetry={() => void advanceLaunch(props.launch.id)}
              onUseLocalBase={() => void advanceLaunch(props.launch.id, local())}
            >
              {restore(false)}
              <If when={props.launch.threadId && choice().issueUrl}>
                <Button label={t("new.launch.skipIssue")} onPress={() => void advanceLaunch(props.launch.id, { issueUrl: undefined })} />
              </If>
            </LaunchFailure>
          )}
        </If>
      </View>
    </Scroll>
  );
}
