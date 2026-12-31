import { openUrl, untracked } from "nsh";
import { t } from "nsh/i18n";
import type { RenamePlace } from "../../shared/rename";
import type { ThreadView } from "../../store/types";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import { WorkstreamMenu } from "../workstream/WorkstreamMenu";
import { CopyTitleItem, EndItems, LinkedItem, MoveMenu, NameItems, NewOnBranchItem } from "./threadItems";

type ThreadMenuProps = { thread: ThreadView; renameIn: RenamePlace };

export function ThreadMenu(props: ThreadMenuProps) {
  return <If when={props.thread.workstream} else={<ChatMenu {...props} />}><WorkstreamMenu {...props} /></If>;
}

function ChatMenu(props: ThreadMenuProps) {
  const page = untracked(() => props.thread.cloudUrl);
  return (
    <>
      <NameItems {...props} />
      <MenuSeparator />
      <NewOnBranchItem thread={props.thread} />
      <MoveMenu thread={props.thread} />
      <If when={page}>
        {(url) => <MenuItem testID="thread-menu-cloud" icon="cloud" label={t("agent.openCloudPage")} onSelect={() => void openUrl(url())} />}
      </If>
      <LinkedItem thread={props.thread} />
      <CopyTitleItem thread={props.thread} />
      <MenuSeparator />
      <EndItems thread={props.thread} />
    </>
  );
}
