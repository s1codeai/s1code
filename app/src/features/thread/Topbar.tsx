import { View } from "nsh";
import { t } from "nsh/i18n";
import { currentThread } from "../../store/selection";
import { isLive, threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { isNarrow } from "../../ui/layout";
import { ContextMenu, Menu, MenuIconTrigger } from "../../ui/Menu";
import { TitleLabel } from "../../ui/TitleBar";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { isRenaming, startRename } from "../../shared/rename";
import { finishThreadRename } from "../sidebar/actions";
import { ThreadMenu } from "../sidebar/ThreadMenu";
import { threadFailure } from "../sidebar/view";
import { threadTitle } from "../../shared/names";
import { WorkstreamMenu } from "../workstream/WorkstreamMenu";
import { PullRequestChip } from "./PullRequests";
import { ThreadTools } from "../workbench/DetailsCard";
import { IssueChip } from "./Issues";

function titleText(): string {
  const thread = currentThread();
  if (!thread) return t("thread.none");
  return threadTitle(thread);
}

function ThreadTitle(props: { thread: ThreadView }) {
  const editing = () => isRenaming(threadKey(props.thread), "title");
  const label = () => (
    <TitleLabel
      testID="thread-title"
      text={titleText()}
      editing={editing()}
      editLabel={t("more.rename")}
      onDoublePress={() => {
        if (isLive()) startRename(threadKey(props.thread), "title");
      }}
      onEditDone={(value) => finishThreadRename(props.thread, value)}
    />
  );
  return (
    <If when={!isNarrow() && !editing()} else={label()}>
      <ContextMenu failure={threadFailure(props.thread)} trigger={label()}>
        <ThreadMenu thread={props.thread} renameIn="title" />
      </ContextMenu>
    </If>
  );
}

function ProjectMore(props: { thread: ThreadView }) {
  return (
    <If when={isNarrow()}>
      <View class="flex-1" />
      <Menu label={t("thread.more")} align="end" failure={threadFailure(props.thread)} trigger={<MenuIconTrigger icon="more" testID="project-more" />}>
        <WorkstreamMenu thread={props.thread} renameIn="title" />
      </Menu>
    </If>
  );
}

export function Topbar(props: { width: number; room: number }) {
  return (
    <If when={currentThread()} else={<TitleLabel testID="thread-title" text={titleText()} />}>
      {(thread) => <If when={!thread().workstream} else={<ProjectMore thread={thread()} />}>
        <>
          <ThreadTitle thread={thread()} />
          <EnvIndicator testID="thread-env" envId={thread().envId} labeled={props.width > 760} tip />
          <If when={props.width > 400}>
            <PullRequestChip thread={thread()} />
            <IssueChip thread={thread()} />
          </If>
          <View class="flex-1" />
          <ThreadTools thread={thread()} width={props.width} room={props.room} />
        </>
      </If>}
    </If>
  );
}
