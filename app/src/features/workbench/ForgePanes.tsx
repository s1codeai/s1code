import type { JSX } from "nsh";
import { loadForgePullRequest } from "../../store/forge";
import type { ThreadView } from "../../store/types";
import { addToComposer } from "../forge/handoff";
import { LinkHereItem, pullThing } from "../forge/LinkItems";
import { PullRequestDetail } from "../forge/PullRequestDetail";
import { pullRequestTarget, reviewEntryKey } from "../forge/targets";
import { IssuePanel } from "./IssuePanel";
import { PullRequestPanel } from "./PullRequestPanel";

export type PullPlace = { url: string; number: number; stackAnchor?: string; issueAnchor?: string };

export function IssuePane(props: { thread: ThreadView; url: string; none: JSX.Element }) {
  return (
    <If when={props.thread.issues.find((link) => link.url === props.url)} else={props.none}>
      {(link) => <IssuePanel thread={props.thread} issue={link()} />}
    </If>
  );
}

export function PullPane(props: { thread: ThreadView; place: PullPlace; none: JSX.Element }) {
  const { place } = props;
  const pr = () => {
    const links = props.thread.pullRequests;
    const linked = links.find((link) => link.url === place.url);
    if (linked) return linked;
    const anchor = links.find((link) => link.url === place.stackAnchor);
    if (!anchor) return null;
    return { host: anchor.host, repository: anchor.repository, number: place.number, url: place.url, isDraft: false, watching: false, repairs: 0 };
  };
  const issueTarget = () => {
    const issue = props.thread.issues.find((item) => item.url === place.issueAnchor);
    if (!issue) return;
    return pullRequestTarget(place.url, { envId: props.thread.envId, projectId: props.thread.projectId,
      repository: issue.key.scope, host: issue.key.host, number: place.number });
  };
  return (
    <If when={pr()} else={
      <If when={issueTarget()} else={props.none}>
        {(target) => <PullRequestDetail target={target()} allowWrite={!props.thread.archived}
          handoff={props.thread.archived ? undefined : (message) => addToComposer(props.thread, place.url, place.number, message)}
          url={place.url} scopeKey={reviewEntryKey({ kind: "pullRequests", target: target(), url: place.url })}
          readKey={() => JSON.stringify(target())} read={(section, cursor, key) => loadForgePullRequest(target(), section, cursor, key)}
          slots={{ linkItem: () => <LinkHereItem thread={props.thread} thing={pullThing(place)} /> }} />}
      </If>
    }>
      {(link) => <PullRequestPanel thread={props.thread} pr={link()} />}
    </If>
  );
}
