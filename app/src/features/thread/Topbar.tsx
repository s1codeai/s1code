import { View } from "nsh";
import { t } from "nsh/i18n";
import { currentThread, source, type ThreadView } from "../../store/client";
import { IconButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { ContextMenu } from "../../ui/Menu";
import { Tip } from "../../ui/Tip";
import { TitleLabel } from "../../ui/TitleBar";
import { MainTitleBar } from "../shell/Chrome";
import { EnvIndicator } from "../shell/EnvIndicator";
import { detailsOpen, isRenaming, startRename, toggleDetails, toggleWorkbench, workbenchOpen } from "../shell/state";
import { finishThreadRename, threadKey } from "../sidebar/actions";
import { ThreadMenu } from "../sidebar/ThreadMenu";

function titleText(): string {
  const thread = currentThread();
  if (!thread) return t("thread.none");
  return thread.title || t("thread.untitled");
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
        if (source() === "live") startRename(threadKey(props.thread), "title");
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
    <MainTitleBar>
      <If when={currentThread()} else={<TitleLabel testID="thread-title" text={titleText()} />}>
        {(thread) => (
          <>
            <ThreadTitle thread={thread()} />
            <EnvIndicator testID="thread-env" envId={thread().envId} />
          </>
        )}
      </If>
      <View class="flex-1" />
      <If when={!workbenchOpen()}>
        <IconButton
          icon="details"
          label={detailsOpen() ? t("details.hide") : t("details.show")}
          tooltip={<Tip label={detailsOpen() ? t("details.hide") : t("details.show")} shortcut="mod+shift+b" placement="bottom" />}
          selected={detailsOpen()}
          onPress={toggleDetails}
          testID="toggle-details"
        />
        <IconButton
          icon="panel"
          label={t("workbench.show")}
          tooltip={<Tip label={t("workbench.show")} shortcut="mod+alt+b" placement="bottom" />}
          onPress={toggleWorkbench}
          testID="toggle-workbench"
        />
      </If>
    </MainTitleBar>
  );
}
