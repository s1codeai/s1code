import { computed } from "nsh";
import { hideWorkbench, openWorkbench } from "../../shared/panes";
import { isOnline } from "../../store/session";
import { loadPullRequestPanel } from "../../store/threads";
import type { PullRequestPanelTab, PullRequestView, ThreadView } from "../../store/types";
import { LinkedThreadsButton, useLinkedForgeThreads } from "../forge/LinkedThreads";
import { addToComposer, useThreadPullRequestActions } from "../forge/PullRequestActions";
import { PullRequestDetail, usePullRequestRead } from "../forge/PullRequestDetail";
import { pullRequestKey } from "./pullRequestStatus";

export { checksStateLabel, openPullRequestAt, pullRequestFocus, pullRequestStatus } from "./pullRequestStatus";

type Target = { thread: ThreadView; pr: PullRequestView };

function readKey(props: Target) {
  const { pr } = props;
  return JSON.stringify([pullRequestKey(props.thread, pr), pr.state, pr.isDraft, pr.watching, pr.checksState, pr.reviewDecision, pr.syncedAt]);
}

export function loadPanel(props: Target, tab: () => PullRequestPanelTab, cursor: () => string | null) {
  const source = computed(() => isOnline(props.thread.envId) ? JSON.stringify([readKey(props), tab(), cursor()]) : null);
  return usePullRequestRead(source, () => loadPullRequestPanel(props.thread, props.pr, tab(), cursor()));
}

export function PullRequestPanel(props: Target) {
  const target = () => ({
    envId: props.thread.envId, projectId: props.thread.projectId, host: props.pr.host,
    repository: props.pr.repository, number: props.pr.number,
  });
  const linked = useLinkedForgeThreads(() => "pullRequests", target);
  return (
    <PullRequestDetail target={target()} allowWrite={!props.thread.archived} stackMerge={Boolean(props.pr.stackKind)}
      handoff={props.thread.archived ? undefined : (message) => addToComposer(props.thread, message)} envId={props.thread.envId} repository={props.pr.repository} number={props.pr.number} url={props.pr.url}
      title={props.pr.title ?? undefined} scopeKey={pullRequestKey(props.thread, props.pr)}
      readKey={() => readKey(props)} read={(section, cursor) => loadPullRequestPanel(props.thread, props.pr, section, cursor ?? null)}
      slots={{ actions: () => <LinkedThreadsButton count={linked().length} url={props.pr.url} /> }}
      useActions={(state) => useThreadPullRequestActions({ get thread() { return props.thread; }, get pr() { return props.pr; }, context: "thread" }, state)}
      onBack={() => openWorkbench("linked")} onCollapse={hideWorkbench} />
  );
}
