import { batch, cleanup, computed, keymap, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { openSideChat, showFloatingChat } from "../../shared/panes";
import { openThread } from "../../store/selection";
import { isDelivering } from "../../store/threads";
import type { ThreadView } from "../../store/types";
import { corner } from "../../ui/control";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { composerGutter, readingPane } from "../../ui/layout";
import { Menu, MenuIconTrigger, MenuItem } from "../../ui/Menu";
import { glide, Grow, Spinner } from "../../ui/motion";
import { PanelBar } from "../../ui/PanelBar";
import { Pressable } from "../../ui/Pressable";
import { floating } from "../../ui/styles";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { Composer } from "../composer/Composer";
import { LaunchComposer, LaunchPage } from "../newthread/LaunchPage";
import { StartComposer, type StartIds } from "../newthread/StartComposer";
import { StatusGlyph } from "../sidebar/StatusGlyph";
import { markSeen, rowState, type RowState } from "../sidebar/view";
import { chatDisplay } from "../thread/chatDisplay";
import { Conversation } from "../thread/Conversation";
import { ThreadResults } from "../thread/ThreadResults";
import { sideScope, ThreadScopeContext } from "../thread/scope";
import { bringToMainChat, isSideChat, sideChatAnswer } from "../workbench/actions";
import { useReviewChat, type ReviewChatState } from "./reviewChats";

export { useReviewChat };

const edge = 12;
const widest = 420;
const tallest = 560;
const headroom = 56;

const marked: Record<RowState, boolean> = {
  attention: true, error: true, working: true, waiting: true, unread: true, draft: false, done: false,
};

export function ReviewChat(props: { chat: ReviewChatState }) {
  const { chat } = props;
  const area = signal({ width: 0, height: 0 });
  const label = () => t("pr.chat", { number: chat.number() });
  const state = () => {
    const thread = chat.thread();
    const current = thread && rowState(thread);
    return current && marked[current] ? current : undefined;
  };
  return (
    <View class="absolute inset-0 z-20 pointer-events-box-none" onLayout={({ bounds }) => area.set(bounds.size)}>
      <Grow open={!chat.open() && chat.blocked() === null} origin="bottom right" class="absolute bottom-3 right-3">
        <View class={`relative shadow-md ${corner.round} ${floating}`}>
          <Pressable shape="float" label={label()} tooltip={<Tip label={label()} placement="left" />} testID="pr-chat-open" onPress={chat.show}>
            <Icon name="chat" size={18} tone="2" hoverTone="1" />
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

function ChatPanel(props: { chat: ReviewChatState; width: number; room: number; label: string }) {
  const { chat } = props;
  const thread = chat.thread;
  watch(computed(() => chat.identity()), () => {
    const current = thread();
    showFloatingChat(current ? { envId: current.envId, threadId: current.threadId } : null);
  });
  watch(() => [chat.open(), thread()] as const, ([open, current]) => { if (open && current) markSeen(current); });
  cleanup(() => showFloatingChat(null));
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
  return (
    <ThreadScopeContext.Provider value={sideScope}>
      <View ref={flow} testID="pr-chat" accessibilityLabel={props.label}
        class={`flex-col overflow-hidden border border-line-2 bg-background shadow-lg ${corner.dock} ${readingPane}`}
        style={{ width: props.width, height: talking() ? height() : undefined, maxHeight: height() }}
        onFocusIn={() => focused.set(true)} onFocusOut={() => focused.set(false)}>
        <PanelBar>
          <View class="min-w-0 flex-1 flex-row items-center gap-1.5 pl-2">
            <Txt size="small" tone="2" lines={1} shrink testID="pr-chat-title">{title()}</Txt>
            <If when={thread()?.busy || chat.launch()}><Spinner size={14} /></If>
          </View>
          <If when={talking() ? thread() : undefined}>{(current) => <ChatMenu chat={chat} thread={current()} title={title()} />}</If>
          <IconButton icon="chevron-down" label={t("pr.chatHide")} tip={{ shortcut: "escape" }} testID="pr-chat-hide" onPress={chat.hide} />
        </PanelBar>
        <If when={thread() ? undefined : chat.launch()} else={
          <If when={thread()} else={<ChatStart chat={chat} />}>
            <ThreadResults>
              <If when={talking()}><Conversation display={chatDisplay} /></If>
              <View class={`w-full shrink-0 pb-2.5 ${composerGutter}`} classList={{ "pt-2.5": !talking() }}>
                <Composer floating />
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

function ChatMenu(props: { chat: ReviewChatState; thread: ThreadView; title: string }) {
  const side = () => isSideChat(props.thread);
  const openFull = () => batch(() => {
    const { envId, threadId, parentThreadId } = props.thread;
    props.chat.hide();
    if (side() && props.chat.parent()) openSideChat(threadId, envId, parentThreadId);
    else openThread(threadId, envId);
  });
  return (
    <Menu label={t("pr.chatOptions")} align="end" trigger={<MenuIconTrigger icon="more" label={t("pr.chatOptions")} testID="pr-chat-options" />}>
      <MenuItem icon="new-chat" label={t("pr.chatNew")} testID="pr-chat-new" disabled={props.thread.busy} onSelect={props.chat.renew} />
      <MenuItem icon="external" label={t("pr.chatOpenFull")} testID="pr-chat-full" onSelect={openFull} />
      <If when={side()}>
        <MenuItem icon="reply" label={t("sideChat.bringBack")} disabled={!sideChatAnswer()} onSelect={() => bringToMainChat(props.title)} />
      </If>
    </Menu>
  );
}

const startIds: StartIds = {
  input: "pr-chat-input", bar: "pr-chat-bar", plus: "pr-chat-plus", send: "pr-chat-send", controls: "pr-chat-controls", menu: "pr-chat-agent-menu", agent: "pr-chat-agent",
};

function ChatStart(props: { chat: ReviewChatState }) {
  const { chat } = props;
  return (
    <View class={`w-full shrink-0 pb-2.5 pt-2.5 ${composerGutter}`}>
      <StartComposer envId={chat.envId()} project={chat.project()} draftKey={chat.draftKey()} model={chat.model()} permission={chat.permission()}
        filesFrom={chat.forks() ? chat.parent()?.threadId : undefined} permissionCeiling={chat.forks() ? chat.parent()?.permissionMode : undefined}
        agentLockReason={chat.forks() ? t("agent.childLocked") : undefined}
        placeholder={chat.placeholder()} ids={startIds} autoFocus onChoose={chat.choose} onPermission={chat.permit} onSend={chat.send} />
    </View>
  );
}
