import { computed } from "nsh";
import { isOnline } from "../../store/session";
import { loadPullRequestPanel } from "../../store/threads";
import type { PullRequestPanelTab, PullRequestView, ThreadView } from "../../store/types";
import { LinkedThreadsButton, useLinkedForgeThreads } from "../forge/LinkedThreads";
import { useThreadPullRequestActions } from "../forge/PullRequestActions";
import { PullRequestDetail } from "../forge/PullRequestDetail";
import { usePullRequestRead } from "../forge/pullRequestReads";
import { pullRequestKey } from "./pullRequestStatus";

export { checksStateLabel, openPullRequestAt, pullRequestFocus, pullRequestStatus } from "./pullRequestStatus";

type Target = { thread: ThreadView; pr: PullRequestView };

function readKey(props: Target) {
  const { pr } = props;
  return JSON.stringify([pullRequestKey(props.thread, pr), pr.state, pr.isDraft, pr.watching, pr.watchedHeadSha, pr.checksState, pr.reviewDecision, pr.updatedAt, pr.commentCount]);
}

export function loadPanel(props: Target, tab: () => PullRequestPanelTab, cursor: () => string | null, scope?: () => string) {
  const source = computed(() => {
    if (!isOnline(props.thread.envId)) return null;
    const key = readKey(props);
    return tab() === "description" && !cursor() ? key : JSON.stringify([key, tab(), cursor()]);
  });
  return usePullRequestRead(source, (key) => loadPullRequestPanel(props.thread, props.pr, tab(), cursor(), key), scope);
}

export const pullRequestReadKey = readKey;

export function PullRequestPanel(props: Target) {
  const target = () => ({
    envId: props.thread.envId, projectId: props.thread.projectId, host: props.pr.host,
    repository: props.pr.repository, number: props.pr.number,
  });
  const linked = useLinkedForgeThreads(() => "pullRequests", target);
  return (
    <PullRequestDetail chatParent={props.thread} watchedHead={props.pr.watchedHeadSha} target={target()} allowWrite={!props.thread.archived} stackMerge={Boolean(props.pr.stackKind)}
      url={props.pr.url} title={props.pr.title ?? undefined} scopeKey={pullRequestKey(props.thread, props.pr)}
      readKey={() => readKey(props)} read={(section, cursor, key) => loadPullRequestPanel(props.thread, props.pr, section, cursor ?? null, key)}
      slots={{ actions: () => <LinkedThreadsButton count={linked().length} url={props.pr.url} /> }}
      useActions={(state) => useThreadPullRequestActions({ get thread() { return props.thread; }, get pr() { return props.pr; }, context: "thread" }, state)}
      snapshot={props.pr} />
  );
}
