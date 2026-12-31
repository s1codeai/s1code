import { computed, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { slow } from "../../lib/reactive";
import { report, reportAsync } from "../../shared/feedback";
import { agentKind } from "../../shared/models";
import { threadTitle } from "../../shared/names";
import { chooseFilter, projectChat, projectFilter, showProjectChat, type ChatFilter } from "../../shared/projectPanel";
import { isRenaming } from "../../shared/rename";
import { isOnline, threadKey, threadOf } from "../../store/session";
import { cancelRun, stageMessage } from "../../store/threads";
import type { FeedStoppedView, ThreadView } from "../../store/types";
import { workstreamBook } from "../../store/workstreams";
import { AgentLogo } from "../../ui/AgentLogo";
import { Button } from "../../ui/Button";
import { ControlRow } from "../../ui/ControlRow";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { InlineInput } from "../../ui/InlineInput";
import { ListItem } from "../../ui/ListItem";
import { ContextMenu, Menu, MenuIconTrigger } from "../../ui/Menu";
import { Spinner, Turned } from "../../ui/motion";
import { PageTabs } from "../../ui/PageTabs";
import { StatusGlyph } from "../sidebar/StatusGlyph";
import { Txt } from "../../ui/Txt";
import { createPickerPanel, SidePickerPanel } from "../composer/ModelPicker";
import { doneAction, finishThreadRename } from "../sidebar/actions";
import { isBeingRemoved, rowAge, threadFailure } from "../sidebar/view";
import { systemText } from "../thread/describe";
import { pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { membersOf, statusOf } from "../workbench/AgentCrew";
import type { CrewMember } from "../workbench/crew";
import { memberLine } from "./chatLine";
import { ChatMenu } from "./ChatMenu";
import { chatRows, openPullRequestOf, type ChatGroup } from "./groups";
import { BackButton, chatsBeside, Empty, Filtered, PaneBar, PaneScroll } from "./parts";
import { ProjectChatView } from "./ProjectChatView";
import { startTalk } from "./talk";

const filterLabels: Record<ChatFilter, () => string> = {
  open: () => t("workstream.chats.open"),
  done: () => t("workstream.group.done"),
};
const filters: ChatFilter[] = ["open", "done"];

function ChatMark(props: { member: CrewMember; group: ChatGroup }) {
  const thread = () => props.member.thread;
  const pr = () => (props.group === "ready" ? openPullRequestOf(thread()) : undefined);
  return (
    <If when={props.group !== "waiting"} else={<StatusGlyph state="attention" label={statusOf(props.member)} />}>
      <If when={pr()} else={
        <AgentLogo kind={agentKind(thread().agentId, thread().envId)} cloud={thread().cloud} size={16} mono={props.group === "running" ? "1" : "3"} pulse={props.group === "running"} />
      }>
        {(link) => <Icon name={pullRequestIcon(link())} size={16} tone={pullRequestTone(link())} />}
      </If>
    </If>
  );
}

function ChatRow(props: { project: ThreadView; member: CrewMember; group: ChatGroup; stopped?: FeedStoppedView; selected: boolean; onModel: () => void }) {
  const thread = () => props.member.thread;
  const editing = computed(() => isRenaming(threadKey(thread()), "panel"));
  const online = () => isOnline(thread().envId);
  const removing = slow(() => isBeingRemoved(thread()));
  const menu = () => <ChatMenu project={props.project} thread={thread()} onModel={props.onModel} />;
  return (
    <ContextMenu failure={threadFailure(thread())} trigger={
      <ListItem testID={`project-chat-${thread().threadId}`} label={threadTitle(thread())} tone="1" selected={props.selected}
        editor={editing() ? <InlineInput testID="project-chat-name" value={thread().title} label={t("more.rename")} onDone={(value) => finishThreadRename(thread(), value)} /> : undefined}
        leading={<View class="size-4 shrink-0 items-center justify-center"><ChatMark member={props.member} group={props.group} /></View>}
        description={<Txt size="small" tone={props.group === "waiting" ? "warning" : "3"} lines={1}>{props.stopped ? systemText(props.stopped.code) : memberLine(props.member)}</Txt>}
        accessory={<If when={props.stopped}><ControlRow height={24}><Button variant="outline" label={t("feed.continue")} disabled={!online()} testID={`project-chat-continue-${thread().threadId}`}
          onPress={() => report(stageMessage(thread(), t("feed.continueMessage")))} /></ControlRow></If>}
        trailing={
          <If when={!removing()} else={<Spinner size={16} label={t("thread.deleting")} />}>
            <Txt size="small" tone="4" lines={1} tabular>{rowAge(thread().updatedAt)}</Txt>
          </If>
        }
        actions={
          <>
            <If when={thread().busy} else={
              <IconButton icon={doneAction(thread()).icon} label={doneAction(thread()).label} disabled={!online()} tip testID={`project-chat-done-${thread().threadId}`} onPress={() => doneAction(thread()).run()} />
            }>
              <IconButton icon="stop" label={t("composer.stop")} disabled={!online()} tip testID={`project-chat-stop-${thread().threadId}`} onPress={() => void reportAsync(cancelRun(thread().envId, thread().threadId))} />
            </If>
            <Menu label={t("thread.more")} align="end" failure={threadFailure(thread())}
              trigger={<MenuIconTrigger icon="more" variant="row" testID={`project-chat-menu-${thread().threadId}`} />}>{menu()}</Menu>
          </>
        }
        onPress={() => showProjectChat(props.project, thread())} />
    }>
      {menu()}
    </ContextMenu>
  );
}

function ChatList(props: { project: ThreadView; selected?: string; onModel: (thread: ThreadView) => void }) {
  const book = workstreamBook(() => props.project);
  const filter = () => projectFilter(props.project, "chats");
  const rows = computed(() => chatRows(membersOf(props.project), filter()));
  const stopped = (thread: ThreadView) => book().stopped.find((entry) => entry.threadId === thread.threadId);
  const head = () => (
    <PaneBar actions={<IconButton icon="plus" label={t("workstream.newChat")} tip testID="project-chats-new" onPress={() => startTalk(props.project, "chat")} />}>
      <PageTabs variant="bar" label={t("workstream.tab.chats")} value={filter()} options={filters.map((value) => ({ value, label: filterLabels[value](), testID: `project-chats-${value}` }))}
        onChange={(next) => chooseFilter(props.project, "chats", next)} />
    </PaneBar>
  );
  return (
    <PaneScroll project={props.project} testID="project-chats" head={head()} class="p-2 pb-6" place={`project-chats:${threadKey(props.project)}`}>
      <Filtered value={filter()} order={filters} class="flex-1">
        {(shown) => (
          <If when={rows().length > 0} else={<Empty title={shown === "done" ? t("workstream.noneDone") : t("workstream.empty")} text={shown === "done" ? t("workstream.noneDoneHint") : t("workstream.emptyHint")} testID="project-chats-empty" />}>
            <Each of={rows()} key={(row) => threadKey(row.member.thread)}>
              {(row) => <ChatRow project={props.project} member={row().member} group={row().group} stopped={stopped(row().member.thread)} selected={row().member.thread.threadId === props.selected}
                onModel={() => props.onModel(row().member.thread)} />}
            </Each>
          </If>
        )}
      </Filtered>
    </PaneScroll>
  );
}

export function ProjectChats(props: { project: ThreadView }) {
  const picker = createPickerPanel();
  const open = computed(() => {
    const chosen = projectChat(threadKey(props.project));
    return chosen ? threadOf(chosen.threadId, chosen.envId) : undefined;
  });
  let listed = untracked(open) === undefined;
  const from = () => {
    const step = listed && !chatsBeside() ? 1 : undefined;
    listed = false;
    return step;
  };
  const back = () => {
    const step = listed || chatsBeside() ? undefined : -1;
    listed = true;
    return step;
  };
  const chooseModel = (thread: ThreadView) => {
    showProjectChat(props.project, thread);
    picker.set({});
  };
  return (
    <SidePickerPanel.Provider value={picker}>
      <View class="min-h-0 flex-1 flex-row">
        <If when={chatsBeside() || !open()}>
          <View class="min-h-0" classList={{ "w-85 shrink-0 border-r border-line-1": chatsBeside(), "flex-1": !chatsBeside() }}>
            <Turned from={untracked(back)} class="min-h-0 flex-1">
              <ChatList project={props.project} selected={chatsBeside() ? open()?.threadId : undefined} onModel={chooseModel} />
            </Turned>
          </View>
        </If>
        <If when={open()} else={<If when={chatsBeside()}><Empty title={t("workstream.pickChat")} text={t("workstream.pickChatHint")} testID="project-chat-none" /></If>}>
          {(chat) => (
            <Turned from={untracked(from)} class="min-h-0 min-w-0 flex-1">
              <ProjectChatView project={props.project} chat={chat()} onModel={() => chooseModel(chat())} lead={<BackButton project={props.project} />} />
            </Turned>
          )}
        </If>
      </View>
    </SidePickerPanel.Provider>
  );
}
