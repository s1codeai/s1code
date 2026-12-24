import { View } from "nsh";
import { t } from "nsh/i18n";
import { currentThread } from "../../store/selection";
import { isLive, threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { isNarrow } from "../../ui/layout";
import { ContextMenu } from "../../ui/Menu";
import { TitleLabel } from "../../ui/TitleBar";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { isRenaming, startRename } from "../../shared/rename";
import { finishThreadRename } from "../sidebar/actions";
import { ThreadMenu } from "../sidebar/ThreadMenu";
import { threadFailure } from "../sidebar/view";
import { threadTitle } from "../../shared/names";
import { PullRequestChip } from "./PullRequests";
import { ThreadTools } from "../workbench/DetailsCard";
import { workbenchOpen } from "../../shared/panes";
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

export function Topbar(props: { width: number; room: number; covered: boolean }) {
  return (
    <If when={currentThread()} else={<TitleLabel testID="thread-title" text={titleText()} />}>
      {(thread) => (
        <>
          <ThreadTitle thread={thread()} />
          <EnvIndicator testID="thread-env" envId={thread().envId} labeled={props.width > 760} />
          <If when={props.width > 400}>
            <PullRequestChip thread={thread()} />
            <IssueChip thread={thread()} />
          </If>
          <View class="flex-1" />
          <If when={!props.covered}>
            <ThreadTools thread={thread()} over="chat" width={props.width} room={props.room} workbenchToggle={!workbenchOpen()} />
          </If>
        </>
      )}
    </If>
  );
}
