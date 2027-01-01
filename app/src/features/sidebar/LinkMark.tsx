import { setDrawerOpen } from "../../shared/dialogs";
import { hasWorkbench, openIssue, openLinked, openPullRequest, openWorkbench } from "../../shared/panes";
import { threadKey } from "../../store/session";
import type { PullRequestView, ThreadIssueView, ThreadView } from "../../store/types";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Swap } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import type { Tone } from "../../ui/styles";
import { Tip } from "../../ui/Tip";
import { revealThread } from "../shell/navigation";

export type Link = ThreadIssueView | PullRequestView;

export function LinkMark(props: { thread: ThreadView; links: Link[]; label: string; icon: IconName; tone: Tone; testID: string }) {
  const open = () => {
    const [only] = props.links;
    revealThread(props.thread);
    setDrawerOpen(false);
    if (props.links.length !== 1 || !only) {
      if (hasWorkbench(props.thread)) openWorkbench("linked");
      else openLinked(props.thread);
    }
    else if ("key" in only) openIssue(props.thread, only);
    else openPullRequest(props.thread, only);
  };
  return (
    <Pressable shape="rowMark" label={props.label} tooltip={<Tip label={props.label} placement="top" />} testID={props.testID} onPress={open}>
      <Swap value={`${props.icon}:${props.tone}`} identity={threadKey(props.thread)}>
        <Icon name={props.icon} size={16} tone={props.tone} />
      </Swap>
    </Pressable>
  );
}
