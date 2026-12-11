import { View } from "nsh";
import { t } from "nsh/i18n";
import { currentThread } from "../../store/selection";
import { isLive, threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { IconButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { ContextMenu } from "../../ui/Menu";
import { Tip } from "../../ui/Tip";
import { TitleLabel } from "../../ui/TitleBar";
import { MainTitleBar } from "../shell/Chrome";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { detailsOpen, toggleDetails } from "../../shared/layout";
import { isRenaming, startRename } from "../../shared/rename";
import { toggleWorkbench, workbenchOpen } from "../../shared/panes";
import { finishThreadRename } from "../sidebar/actions";
import { ThreadMenu } from "../sidebar/ThreadMenu";
import { threadTitle } from "../../shared/names";
import { shortcuts } from "../../shared/shortcuts";
import { PullRequestChip } from "./PullRequests";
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
      <ContextMenu trigger={label()}>
        <ThreadMenu thread={props.thread} renameIn="title" />
      </ContextMenu>
    </If>
  );
}

export function Topbar() {
  return (
    <MainTitleBar besideWorkbench>
      <If when={currentThread()} else={<TitleLabel testID="thread-title" text={titleText()} />}>
        {(thread) => (
          <>
            <ThreadTitle thread={thread()} />
            <EnvIndicator testID="thread-env" envId={thread().envId} labeled={!isNarrow()} />
            <PullRequestChip thread={thread()} />
            <IssueChip thread={thread()} />
          </>
        )}
      </If>
      <View class="flex-1" />
      <IconButton
        icon="details"
        label={detailsOpen() ? t("details.hide") : t("details.show")}
        tooltip={<Tip label={detailsOpen() ? t("details.hide") : t("details.show")} shortcut={shortcuts.details} placement="bottom" />}
        selected={detailsOpen()}
        onPress={toggleDetails}
        testID="toggle-details"
      />
      <If when={!workbenchOpen()}>
        <IconButton
          icon="workbench"
          label={t("workbench.show")}
          tooltip={<Tip label={t("workbench.show")} shortcut={shortcuts.workbench} placement="bottom" />}
          onPress={toggleWorkbench}
          testID="toggle-workbench"
        />
      </If>
    </MainTitleBar>
  );
}
