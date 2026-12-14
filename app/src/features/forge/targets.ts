import { signal } from "nsh";
import type { ForgeEntryView, ForgeListKind, ForgeTargetView } from "../../store/types";
import { isOnline, workspaces } from "../../store/session";

type PullRequestReference = Pick<ForgeTargetView, "host" | "repository" | "number">;

export type ReviewEntry = {
  kind: ForgeListKind;
  target: ForgeTargetView;
  url: string;
  title?: string;
  row?: ForgeEntryView;
};

export const requestedPullRequest = signal<{ url: string; guideTarget?: ForgeTargetView } | null>(null);

function forgeReference(url: string, kind: "pull" | "issues"): PullRequestReference | undefined {
  const match = /^https?:\/\/([\w.-]+)\/([\w.-]+\/[\w.-]+)\/(pull|issues)\/([1-9]\d*)\/?(?:[?#].*)?$/i.exec(url);
  if (!match || match[3]?.toLowerCase() !== kind) return;
  const [, host, repository, , rawNumber] = match;
  const number = Number(rawNumber);
  if (!host || !repository || !Number.isSafeInteger(number) || number > 0xffffffff) return;
  return { host, repository, number };
}

export const pullRequestFromUrl = (url: string) => forgeReference(url, "pull");
export const issueFromUrl = (url: string) => forgeReference(url, "issues");

function repositoryOf(value: Pick<ForgeTargetView, "host" | "repository">) {
  return `${value.host}/${value.repository}`.toLowerCase();
}

export function pullRequestTarget(url: string, context?: ForgeTargetView): ForgeTargetView | undefined {
  const reference = pullRequestFromUrl(url);
  if (!reference) return;
  const key = repositoryOf(reference);
  if (context && repositoryOf(context) === key) return { ...context, ...reference };
  const project = workspaces().find((project) => isOnline(project.envId)
    && project.repositoryIdentity?.canonicalKey.toLowerCase() === key);
  if (project) return { ...reference, envId: project.envId, projectId: project.projectId };
}

export function reviewEntryKey(entry: ReviewEntry) {
  return JSON.stringify([entry.kind, entry.target.envId, repositoryOf(entry.target), entry.target.number]);
}
