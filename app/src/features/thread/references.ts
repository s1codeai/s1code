import { t } from "nsh/i18n";
import { joinParts } from "../../i18n/format";
import { projectOf, agentOf, threadOf } from "../../store/session";
import { modelFamilyName, modelOf } from "../../store/models";
import type { PullRequestState, ThreadRef, ThreadView } from "../../store/types";
import type { MentionHint, MentionState } from "../../ui/Mention";
import type { ForgeThing } from "../forge/LinkItems";
import { issueFromUrl, pullRequestFromUrl, sameLink } from "../forge/targets";
import { agentName, workspaceName } from "../../shared/names";

export function modelReference(agentId: string, modelId: string, envId: string): { label: string; agentKind: string; hint: MentionHint } | undefined {
  const agent = agentOf(agentId, envId);
  const model = modelOf(agent, modelId);
  if (!agent || !model) return undefined;
  const label = modelFamilyName(model);
  return { label, agentKind: agent.kind, hint: { label, detail: agent.name } };
}

export function threadHint(target: ThreadRef, fallback: string): MentionHint {
  const thread = threadOf(target.threadId, target.envId);
  if (!thread) return { label: fallback || t("link.chat"), detail: t("link.openChat") };
  const project = projectOf(thread);
  return {
    label: thread.title || fallback || t("link.chat"),
    detail: joinParts([workspaceName(project), agentName(thread.agentId, thread.envId)].filter(Boolean)),
  };
}

export function fileHint(path: string, line?: number): MentionHint {
  return {
    label: line ? t("detail.location", { path, line }) : path,
    detail: t("link.openFile"),
  };
}

const stateLabels: Record<MentionState, () => string> = {
  open: () => t("pr.open"),
  draft: () => t("pr.draft"),
  merged: () => t("pr.merged"),
  closed: () => t("pr.closed"),
};

function mentionState(state: PullRequestState, draft: boolean): MentionState {
  return state === "open" && draft ? "draft" : state;
}

export function forgeReference(url: string, thread: ThreadView | undefined): ForgeThing & { hint: MentionHint; state?: MentionState } | undefined {
  const pull = pullRequestFromUrl(url);
  const reference = pull ?? issueFromUrl(url);
  if (!reference) return undefined;
  const key = `${reference.repository}#${reference.number}`;
  const place = { url, number: t("pr.number", { number: reference.number }) };
  if (pull) {
    const linked = thread?.pullRequests.find((pr) => sameLink(pr.url, url));
    const state = linked?.state ? mentionState(linked.state, linked.isDraft) : undefined;
    const detail = state ? stateLabels[state]() : t("link.openPullRequest");
    return {
      ...place,
      kind: "pullRequest",
      state,
      hint: linked?.title ? { label: linked.title, detail: joinParts([key, detail]) } : { label: key, detail },
    };
  }
  const issue = thread?.issues.find((entry) => sameLink(entry.url, url));
  const detail = t("link.openIssue");
  return { ...place, kind: "issue", hint: issue?.title ? { label: issue.title, detail: joinParts([key, detail]) } : { label: key, detail } };
}
