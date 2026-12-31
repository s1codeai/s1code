import { computed } from "nsh";
import { openPullRequest } from "../../shared/panes";
import { canWriteSourceControl, isOnline } from "../../store/session";
import { loadIssue, loadIssueComments } from "../../store/threads";
import type { ThreadIssueView, ThreadView } from "../../store/types";
import { IssueDetail, useIssueRead } from "../forge/IssueDetail";
import { UnlinkItem } from "../forge/LinkItems";
import { LinkedThreadsButton, useLinkedForgeThreads } from "../forge/LinkedThreads";
import { pullRequestFromUrl } from "../forge/targets";
import { openWebLink } from "../thread/open";

type Target = { thread: ThreadView; issue: ThreadIssueView };

export const issueReadKey = (props: Target) => JSON.stringify([props.thread.envId, props.thread.threadId, props.issue.url]);

export function useIssueDetail(props: Target) {
  const query = computed(() => isOnline(props.thread.envId) ? issueReadKey(props) : null);
  return useIssueRead(query, (key) => loadIssue(props.thread, props.issue, key));
}

export function IssuePanel(props: Target) {
  const target = () => ({
    envId: props.thread.envId, projectId: props.thread.projectId, host: props.issue.key.host,
    repository: props.issue.key.scope, number: Number(props.issue.key.key),
  });
  const linked = useLinkedForgeThreads(() => "issues", target);
  return (
    <IssueDetail chatParent={props.thread} target={target()} url={props.issue.url} title={props.issue.title}
      readKey={() => issueReadKey(props)} read={(key) => loadIssue(props.thread, props.issue, key)}
      loadOlder={(cursor) => loadIssueComments(props.thread, props.issue, cursor)} writable={canWriteSourceControl(props.thread)}
      onPullRequest={(pr) => {
        const reference = pullRequestFromUrl(pr.url);
        if (reference) openPullRequest(props.thread, { url: pr.url, number: reference.number }, undefined, props.issue.url);
        else openWebLink(pr.url);
      }}
      slots={{
        actions: () => <LinkedThreadsButton count={linked().length} url={props.issue.url} />,
        linkItem: () => <UnlinkItem thread={props.thread} link={props.issue} />,
      }} />
  );
}
