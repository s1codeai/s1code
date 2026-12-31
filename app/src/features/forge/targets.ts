import { signal } from "nsh";
import type { ForgeEntryView, ForgeListKind, ForgeTargetView } from "../../store/types";
import { isOnline, workspaces } from "../../store/session";

type ForgeReference = Pick<ForgeTargetView, "host" | "repository" | "number">;

export type ReviewEntry = {
  kind: ForgeListKind;
  target: ForgeTargetView;
  url: string;
  title?: string;
  row?: ForgeEntryView;
};

export const openedReview = signal<{ entry: ReviewEntry; followed: boolean } | null>(null);
export const requestedReview = signal<{ url: string; guideTarget?: ForgeTargetView } | null>(null);

const segments: Record<ForgeListKind, string> = { pullRequests: "pull", issues: "issues" };
const reviewKinds = Object.keys(segments) as ForgeListKind[];

function forgeReference(url: string, kind: ForgeListKind): ForgeReference | undefined {
  const match = /^https?:\/\/([\w.-]+)\/([\w.-]+\/[\w.-]+)\/(pull|issues)\/([1-9]\d*)\/?(?:[?#].*)?$/i.exec(url);
  if (!match || match[3]?.toLowerCase() !== segments[kind]) return;
  const [, host, repository, , rawNumber] = match;
  const number = Number(rawNumber);
  if (!host || !repository || !Number.isSafeInteger(number) || number > 0xffffffff) return;
  return { host, repository, number };
}

export const sameLink = (a: string, b: string) => a.replace(/\/+$/, "").toLowerCase() === b.replace(/\/+$/, "").toLowerCase();
export const pullRequestUrl = (place: Pick<ForgeTargetView, "host" | "repository">, number: number) => `https://${place.host}/${place.repository}/pull/${number}`;
export const pullRequestFromUrl = (url: string) => forgeReference(url, "pullRequests");
export const issueFromUrl = (url: string) => forgeReference(url, "issues");

export function reviewReference(url: string): { kind: ForgeListKind; reference: ForgeReference } | undefined {
  for (const kind of reviewKinds) {
    const reference = forgeReference(url, kind);
    if (reference) return { kind, reference };
  }
  return undefined;
}

export function repositoryOf(value: Pick<ForgeTargetView, "host" | "repository">) {
  return `${value.host}/${value.repository}`.toLowerCase();
}

function targetOf(reference: ForgeReference, context?: ForgeTargetView): ForgeTargetView | undefined {
  const key = repositoryOf(reference);
  if (context && repositoryOf(context) === key) return { ...context, ...reference };
  const project = workspaces().find((project) => isOnline(project.envId)
    && project.repositoryIdentity?.canonicalKey.toLowerCase() === key);
  if (project) return { ...reference, envId: project.envId, projectId: project.projectId };
}

export function pullRequestTarget(url: string, context?: ForgeTargetView): ForgeTargetView | undefined {
  const reference = pullRequestFromUrl(url);
  return reference && targetOf(reference, context);
}

export function reviewTarget(url: string, context?: ForgeTargetView): Pick<ReviewEntry, "kind" | "target"> | undefined {
  const found = reviewReference(url);
  const target = found && targetOf(found.reference, context);
  return found && target ? { kind: found.kind, target } : undefined;
}

export function reviewEntryKey(entry: ReviewEntry) {
  return JSON.stringify([entry.kind, entry.target.envId, repositoryOf(entry.target), entry.target.number]);
}

export const rowKind = (row: ForgeEntryView): ForgeListKind => row.pullRequestState ? "pullRequests" : "issues";
export const rowEntry = (row: ForgeEntryView): ReviewEntry => ({ kind: rowKind(row), target: row.target, url: row.url, title: row.title, row });
