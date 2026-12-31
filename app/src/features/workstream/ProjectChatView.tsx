import { View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { threadTitle } from "../../shared/names";
import { isRenaming } from "../../shared/rename";
import { threadKey } from "../../store/session";
import type { PullRequestView, ThreadView } from "../../store/types";
import { cancelRun } from "../../store/threads";
import { reportAsync } from "../../shared/feedback";
import { chatColumn } from "../../ui/appearance";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { InlineInput } from "../../ui/InlineInput";
import { composerGutter, readingPane } from "../../ui/layout";
import { Menu, MenuIconTrigger } from "../../ui/Menu";
import { PanelBar } from "../../ui/PanelBar";
import { Txt } from "../../ui/Txt";
import { ThreadPicker } from "../composer/Composer";
import { LinkItems, pullThing } from "../forge/LinkItems";
import { createPickerPanel, SidePickerPanel } from "../composer/ModelPicker";
import { chatDisplay } from "../thread/chatDisplay";
import { Conversation } from "../thread/Conversation";
import { finishThreadRename } from "../sidebar/actions";
import { threadFailure } from "../sidebar/view";
import { ChatMenu } from "./ChatMenu";
import { sideScope, ThreadScopeContext } from "../thread/scope";
import { ThreadResults } from "../thread/ThreadResults";
import { LinkRow, pullRequestLook } from "../workbench/LinkRow";
import { pullRequestFocus } from "../workbench/pullRequestStatus";
import { asksFrom } from "./asks";
import type { ProjectItemRecord } from "./items";
import { PaneInset } from "./parts";
import { talkAboutChat, toAskOf } from "./talk";
import { showProjectPull } from "./viewer";

const pullState = (pr: PullRequestView) =>
  pr.state === "open" && pr.repairs > 0 ? t("workstream.chat.repairRound", { count: pr.repairs }) : pullRequestFocus(pr).label;

function ChatPullRequests(props: { project: ThreadView; chat: ThreadView }) {
  return (
    <Each of={props.chat.pullRequests} key={(pr) => pr.url}>
      {(pr) => (
        <LinkRow edge="content" testID={`project-chat-pr-${pr().number}`} icon={pullRequestLook(pr()).icon} tone={pullRequestLook(pr()).tone}
          reference={`#${pr().number}`} title={pr().title ?? t("pr.number", { number: pr().number })} detail={pullState(pr())}
          rest={<Txt size="small" tone="3" lines={1}>{pullState(pr())}</Txt>} onPress={() => showProjectPull(props.project, props.chat, pr())}
          items={<LinkItems thing={pullThing(pr())} thread={props.chat} open={() => showProjectPull(props.project, props.chat, pr())} />} menuID={`project-chat-pr-menu-${pr().number}`} />
      )}
    </Each>
  );
}

export function ChatControls(props: { project: ThreadView; chat: ThreadView; onModel?: () => void }) {
  return (
    <>
      <If when={props.chat.busy}>
        <IconButton icon="stop" label={t("composer.stop")} tip testID="project-chat-stop" onPress={() => void reportAsync(cancelRun(props.chat.envId, props.chat.threadId))} />
      </If>
      <Menu label={t("thread.more")} align="end" failure={threadFailure(props.chat)} trigger={<MenuIconTrigger icon="more" testID="project-chat-more" />}>
        <ChatMenu project={props.project} thread={props.chat} onModel={props.onModel} />
      </Menu>
    </>
  );
}

export function ProjectChatView(props: { project: ThreadView; chat: ThreadView; lead?: JSX.Element; trail?: JSX.Element; about?: ProjectItemRecord; onModel?: () => void }) {
  const inset = PaneInset();
  const picker = SidePickerPanel() ?? createPickerPanel();
  const ready = () => sideScope.threadId() === props.chat.threadId && sideScope.envId() === props.chat.envId;
  return (
    <ThreadScopeContext.Provider value={sideScope}>
      <View testID="project-chat" class={`relative min-h-0 min-w-0 flex-1 flex-col bg-background ${readingPane}`} style={{ paddingTop: inset() }}>
        <PanelBar height={24}>
          <If when={inset() === 0}>{props.lead}</If>
          <View class="min-w-0 flex-1" classList={{ "pl-1": inset() === 0, "pl-2": inset() > 0 }}>
            <If when={isRenaming(threadKey(props.chat), "panel")} else={<Txt tone="2" lines={1} testID="project-chat-title">{threadTitle(props.chat)}</Txt>}>
              <InlineInput testID="project-chat-title-input" value={props.chat.title} label={t("more.rename")} onDone={(value) => finishThreadRename(props.chat, value)} />
            </If>
          </View>
          <ChatControls project={props.project} chat={props.chat} onModel={props.onModel} />
          {props.trail}
        </PanelBar>
        <If when={ready()}>
          <ThreadResults>
            <Conversation display={chatDisplay} />
            <View class={`w-full shrink-0 self-center gap-1 pb-3 ${composerGutter}`} style={{ maxWidth: chatColumn() }}>
              <ChatPullRequests project={props.project} chat={props.chat} />
              <View class="flex-row items-center gap-2 pt-1">
                <If when={asksFrom(props.project, props.chat)}>
                  <Button variant="solid" icon="reply" label={t("tools.answer")} testID="project-chat-answer" onPress={() => toAskOf(props.project, props.chat)} />
                </If>
                <Button variant="outline" icon="chat" label={t("talk.short")} testID="project-chat-talk" onPress={() => talkAboutChat(props.project, props.chat, ...(props.about ? [props.about] : []))} />
                <View class="flex-1" />
                <ThreadPicker panel={picker} />
              </View>
            </View>
          </ThreadResults>
        </If>
      </View>
    </ThreadScopeContext.Provider>
  );
}
