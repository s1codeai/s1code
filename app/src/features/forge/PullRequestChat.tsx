import { batch, cleanup, computed, keymap, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { draftAttachments, draftOf, setDraft } from "../../shared/drafts";
import { openSideChat, showFloatingChat } from "../../shared/panes";
import { openThread } from "../../store/selection";
import { agentsIn, canSend } from "../../store/session";
import { isDelivering } from "../../store/threads";
import type { ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { composerGutter, readingPane } from "../../ui/layout";
import { Menu, MenuIconTrigger, MenuItem } from "../../ui/Menu";
import { glide, Grow, Spinner } from "../../ui/motion";
import { PanelBar } from "../../ui/PanelBar";
import { Pressable } from "../../ui/Pressable";
import { errorStatus, StatusLine } from "../../ui/Status";
import { floating } from "../../ui/styles";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { Composer } from "../composer/Composer";
import { ComposerBar } from "../composer/ComposerBar";
import { ModelPicker } from "../composer/ModelPicker";
import { LaunchComposer, LaunchPage } from "../newthread/LaunchPage";
import { StatusGlyph } from "../sidebar/StatusGlyph";
import { markSeen, rowState, type RowState } from "../sidebar/view";
import { Conversation } from "../thread/Conversation";
import { ThreadResults } from "../thread/ThreadResults";
import { sideScope, ThreadScopeContext } from "../thread/scope";
import { bringToMainChat, isSideChat, sideChatAnswer } from "../workbench/actions";
import { usePullRequestChat, type PullRequestChatState } from "./pullRequestChats";

export { usePullRequestChat };

const edge = 12;
const widest = 420;
const tallest = 560;
const headroom = 56;

const marked: Record<RowState, boolean> = {
  attention: true, error: true, working: true, waiting: true, unread: true, draft: false, done: false,
};

export function PullRequestChat(props: { chat: PullRequestChatState }) {
  const { chat } = props;
  const area = signal({ width: 0, height: 0 });
  const label = () => t("pr.chat", { number: chat.number() });
  const state = () => {
    const thread = chat.thread();
    const current = thread && rowState(thread);
    return current && marked[current] ? current : undefined;
  };
  return (
    <View class="absolute inset-0 z-20" style={{ pointerEvents: "box-none" }} onLayout={({ bounds }) => area.set(bounds.size)}>
      <Grow open={!chat.open() && chat.blocked() === null} origin="bottom right" class="absolute bottom-3 right-3">
        <View class={`relative rounded-full shadow-md ${floating}`}>
          <Pressable shape="float" label={label()} tooltip={<Tip label={label()} placement="left" />} testID="pr-chat-open" onPress={chat.show}>
            <Icon name="chat" size={16} tone="2" hoverTone="1" />
          </Pressable>
          <If when={state()}>
            {(value) => <View class="pointer-events-none absolute right-0 top-0 rounded-full bg-raised">
              <StatusGlyph state={value()} needsYou={chat.thread()?.waitingOnUser === true} testID="pr-chat-state" />
            </View>}
          </If>
        </View>
      </Grow>
      <Grow open={chat.open()} origin="bottom right" class="absolute bottom-3 right-3">
        <ChatPanel chat={chat} width={Math.min(widest, area().width - edge * 2)} room={area().height - headroom} label={label()} />
      </Grow>
    </View>
  );
}

function ChatPanel(props: { chat: PullRequestChatState; width: number; room: number; label: string }) {
  const { chat } = props;
  const thread = chat.thread;
  watch(computed(() => chat.identity()), () => {
    const current = thread();
    showFloatingChat(current ? { envId: current.envId, threadId: current.threadId } : null);
  });
  watch(() => [chat.open(), thread()] as const, ([open, current]) => { if (open && current) markSeen(current); });
  cleanup(() => {
    showFloatingChat(null);
    chat.closed();
  });
  const focused = signal(false);
  watch(() => [chat.open(), focused()] as const, ([open, inside]) => {
    if (open) return keymap.bind("escape", chat.hide, inside ? { when: "always", overFocused: true } : { when: "notEditing" });
  });
  const watched = () => sideScope.threadId() === thread()?.threadId;
  const talking = computed(() => {
    const current = thread();
    if (chat.launch()) return true;
    return current !== undefined && (current.hasActivity || current.busy || isDelivering(current) || (watched() && sideScope.itemIds().length > 0));
  });
  const height = () => Math.max(220, Math.min(tallest, props.room));
  const flow = glide(talking, chat.identity, 220);
  const title = () => thread()?.title || chat.launch()?.title || props.label;
  const opening = () => chat.starting() || chat.failed() ? { draftKey: chat.draftKey(), envId: chat.envId(), focus: true } : undefined;
  return (
    <ThreadScopeContext.Provider value={sideScope}>
      <View ref={flow} testID="pr-chat" accessibilityLabel={props.label}
        class={`flex-col overflow-hidden rounded-(--radius-dock) border border-line-2 bg-background shadow-lg ${readingPane}`}
        style={{ width: props.width, height: talking() ? height() : undefined, maxHeight: height() }}
        onFocusIn={() => focused.set(true)} onFocusOut={() => focused.set(false)}>
        <PanelBar>
          <View class="min-w-0 flex-1 flex-row items-center gap-1.5 pl-1.5">
            <Txt size="small" tone="2" lines={1} shrink testID="pr-chat-title">{title()}</Txt>
            <If when={chat.starting() || thread()?.busy || chat.launch()}><Spinner size={14} /></If>
          </View>
          <If when={talking() ? thread() : undefined}>{(current) => <ChatMenu chat={chat} thread={current()} title={title()} />}</If>
          <IconButton icon="chevron-down" size={24} iconSize={14} label={t("pr.chatHide")} tip={{ shortcut: "escape" }} testID="pr-chat-hide" onPress={chat.hide} />
        </PanelBar>
        <If when={thread() ? undefined : chat.launch()} else={
          <If when={thread() || opening()} else={<ChatStart chat={chat} />}>
            <ThreadResults>
              <If when={talking()}><Conversation /></If>
              <View class={`w-full shrink-0 pb-2.5 ${composerGutter}`} classList={{ "pt-2.5": !talking() }}>
                <If when={chat.failed()}>
                  <View class="flex-row items-center gap-2 px-2 pb-2">
                    <View class="min-w-0 flex-1"><StatusLine status={errorStatus(t("pr.chatFailed"))} /></View>
                    <Button size="small" variant="outline" label={t("forge.retry")} onPress={() => void chat.start()} />
                  </View>
                </If>
                <Composer opening={opening()} floating={{ placeholder: () => t("pr.chatPlaceholder"), compose: chat.compose }} />
              </View>
            </ThreadResults>
          </If>
        }>
          {(launch) => <>
            <LaunchPage launch={launch()} />
            <View class={`w-full shrink-0 pb-2.5 ${composerGutter}`}><LaunchComposer launch={launch()} /></View>
          </>}
        </If>
      </View>
    </ThreadScopeContext.Provider>
  );
}

function ChatMenu(props: { chat: PullRequestChatState; thread: ThreadView; title: string }) {
  const side = () => isSideChat(props.thread);
  const openFull = () => batch(() => {
    const { envId, threadId, parentThreadId } = props.thread;
    props.chat.hide();
    if (side() && props.chat.parent()) openSideChat(threadId, envId, parentThreadId);
    else openThread(threadId, envId);
  });
  return (
    <Menu label={t("pr.chatOptions")} align="end" trigger={<MenuIconTrigger icon="more" size={24} iconSize={14} label={t("pr.chatOptions")} testID="pr-chat-options" />}>
      <MenuItem icon="new-chat" label={t("pr.chatNew")} testID="pr-chat-new" disabled={props.thread.busy} onSelect={props.chat.renew} />
      <MenuItem icon="external" label={t("pr.chatOpenFull")} testID="pr-chat-full" onSelect={openFull} />
      <If when={side()}>
        <MenuItem icon="reply" label={t("sideChat.bringBack")} disabled={sideChatAnswer().length === 0} onSelect={() => bringToMainChat(props.title)} />
      </If>
    </Menu>
  );
}

function ChatStart(props: { chat: PullRequestChatState }) {
  const { chat } = props;
  const draft = () => draftOf(chat.draftKey());
  const ready = () => canSend(chat.envId()) && chat.agent() !== undefined && (draft().trim().length > 0 || draftAttachments(chat.draftKey()).length > 0);
  return (
    <View class={`w-full shrink-0 pb-2.5 pt-2.5 ${composerGutter}`}>
      <ComposerBar envId={chat.envId()} project={chat.project()} agentId={chat.agent()?.agentId} inputID="pr-chat-input" barID="pr-chat-bar"
        plusID="pr-chat-plus" sendID="pr-chat-send" attachments={chat.agent()?.capabilities.attachments === true} attachKey={chat.draftKey()} draftKey={chat.draftKey()}
        draft={draft()} placeholder={t("pr.chatPlaceholder")} autoFocus controlsBelow controlsTestID="pr-chat-controls" disabled={!ready()}
        onChange={(text, edit) => setDraft(chat.draftKey(), text, edit)} onSend={(text) => { if (ready()) chat.send(text); }}
        picker={(panel) => <ModelPicker panel={panel} envId={chat.envId()} catalog={agentsIn(chat.envId())} testID="pr-chat-agent-menu" agentTestID="pr-chat-agent"
          selection={chat.model()} permission={chat.permission()} onChoose={chat.choose} onPermission={chat.permit} />} />
    </View>
  );
}
