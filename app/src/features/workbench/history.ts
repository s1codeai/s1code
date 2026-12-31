import { locale } from "nsh";
import { formatAge } from "../../i18n/format";
import type { GitHistoryCommitView, ThreadView } from "../../store/types";

type PullRequest = GitHistoryCommitView["pullRequests"][number];
type Thread = GitHistoryCommitView["threads"][number];

export type HistoryChip =
  | { kind: "branch"; label: string; name: string; remote: string | null }
  | { kind: "remote"; label: string; name: string }
  | { kind: "tag"; label: string; name: string }
  | { kind: "pr"; pr: PullRequest }
  | { kind: "thread"; thread: Thread };

const week = 7 * 24 * 60 * 60 * 1000;

export function shortBranch(name: string, current: string | null): string {
  if (!current) return name;
  const own = current.split("/");
  const parts = name.split("/");
  let shared = 0;
  while (shared < parts.length - 1 && shared < own.length - 1 && parts[shared] === own[shared]) shared++;
  return parts.slice(shared).join("/");
}

function splitRemote(name: string): [string, string] {
  const at = name.indexOf("/");
  return at < 0 ? [name, ""] : [name.slice(0, at), name.slice(at + 1)];
}

export function historyInputs(thread: ThreadView, peers: readonly ThreadView[]): string {
  const status = thread.gitStatus;
  return JSON.stringify([
    thread.worktreeRemoved, thread.worktreeSetup,
    status && [status.branch, status.headSha, status.ahead, status.behind, status.hasUpstream, status.refsRevision, status.dirtyFiles > 0],
    peers.map((peer) => [
      peer.threadId, peer.archived, peer.branch, peer.gitStatus?.branch, peer.worktreePath, peer.worktreeRemoved, Boolean(peer.worktreeSetup),
      peer.pullRequests.map((pr) => [pr.host, pr.repository, pr.number, pr.state, pr.isDraft, pr.baseBranch, pr.stackKind, pr.stackDepth]),
    ]),
  ]);
}

export function historyChips(item: GitHistoryCommitView, current: string | null, titleOf: (threadId: string) => string | undefined = () => undefined): HistoryChip[] {
  const branches = item.refs.filter((ref) => ref.kind === "branch" && !ref.current).map((ref) => ref.name);
  const merged = new Map<string, string>();
  const remotes: HistoryChip[] = [];
  for (const ref of item.refs) {
    if (ref.kind !== "remote") continue;
    const [remote, branch] = splitRemote(ref.name);
    if (!branch || branch === "HEAD") continue;
    if (branches.includes(branch) && !merged.has(branch)) merged.set(branch, remote);
    else if (branch === current) remotes.push({ kind: "remote", label: remote, name: ref.name });
    else remotes.push({ kind: "remote", label: shortBranch(branch, current), name: ref.name });
  }
  return [
    ...branches.map((name): HistoryChip => ({ kind: "branch", label: shortBranch(name, current), name, remote: merged.get(name) ?? null })),
    ...remotes,
    ...item.refs.filter((ref) => ref.kind === "tag").map((ref): HistoryChip => ({ kind: "tag", label: ref.name, name: ref.name })),
    ...item.pullRequests.map((pr): HistoryChip => ({ kind: "pr", pr })),
    ...item.threads.map((thread): HistoryChip => ({
      kind: "thread",
      thread: { ...thread, title: (thread.threadId ? titleOf(thread.threadId) : undefined) ?? thread.title },
    })),
  ];
}

export function chipKey(chip: HistoryChip): string {
  switch (chip.kind) {
    case "branch":
    case "remote":
    case "tag":
      return `${chip.kind}:${chip.name}`;
    case "pr":
      return `pr:${chip.pr.number}`;
    case "thread":
      return `thread:${chip.thread.threadId ?? chip.thread.title}`;
  }
}

export function commitAge(timeMs: number, nowMs: number): string {
  if (nowMs - timeMs < week) return formatAge(timeMs, nowMs, "narrow");
  const sameYear = new Date(timeMs).getFullYear() === new Date(nowMs).getFullYear();
  return new Intl.DateTimeFormat(locale(), sameYear ? { month: "short", day: "numeric" } : { year: "numeric", month: "short" }).format(timeMs);
}

export function commitDate(timeMs: number): string {
  return new Intl.DateTimeFormat(locale(), { dateStyle: "medium", timeStyle: "short" }).format(timeMs);
}

export function commitBody(message: string): string {
  const text = message.trimStart();
  const separator = /\r?\n(?:[ \t]*\r?\n)+/.exec(text);
  return separator ? text.slice(separator.index + separator[0].length).trimEnd() : "";
}
