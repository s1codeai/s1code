import { computed } from "nsh";
import { snapshotResource } from "../../lib/snapshot";
import { inTurn, watch } from "../../lib/reactive";
import { issueComment, issueSetReaction, issueSetState, issueUpdate, loadIssueCandidates, loadIssueTimeline, previewPullRequestReactions, recentTimeline } from "../../store/forge";
import type { ForgeReactionView, ForgeTargetView, IssueCommentView, IssueDetailView, IssueStateView, IssueUpdateView, SetReactionView } from "../../store/types";
import { pressedSlot } from "../../ui/failure";
import { dropRowOverride, forgeRowIdentity, setIssueOverride } from "./listState";
import { sendingID, useOptimistic } from "./optimistic";
import { issueDraft, setIssueDraft, withReturned } from "./reviewDrafts";
import { labelCandidate } from "./ReviewFields";
import { forgeWritable, reviewWrite } from "./writes";

type Change =
  | { kind: "update"; change: IssueUpdateView }
  | { kind: "state"; state: IssueStateView }
  | { kind: "reaction"; change: SetReactionView }
  | { kind: "comment"; body: string; at: string; known: ReadonlySet<string> };

type Reading = { detail: () => IssueDetailView | undefined; loading: () => boolean; failed: () => boolean; refetch: () => void };

export function useIssueWrites(options: {
  target: () => ForgeTargetView; url: () => string; scope: () => string; readKey: () => string | null; online: () => boolean; allow: () => boolean;
  reading: Reading; onChanged: () => void;
}) {
  const { reading } = options;
  const timeline = snapshotResource(options.readKey, recentTimeline, (key) => loadIssueTimeline(options.target(), key), { online: options.online });
  const abilities = () => timeline()?.value;
  const viewer = () => abilities()?.viewer ?? undefined;
  const allowed = () => Boolean(options.readKey() && options.allow() && forgeWritable(options.target().envId));
  const refresh = () => {
    reading.refetch();
    timeline.refetch();
  };
  const local = useOptimistic<Change>();
  watch(() => [reading.loading(), timeline.loading(), reading.failed(), timeline.error()] as const,
    ([loading, timelineLoading, failed, timelineError]) => local.settle(() => !loading && !timelineLoading && !failed && !timelineError));
  const write = async (run: (target: ForgeTargetView) => ReturnType<typeof issueUpdate>, slot = pressedSlot()) => {
    if (!allowed()) return false;
    const target = options.target();
    const ok = await inTurn(options.scope(), () => reviewWrite(() => run(target), undefined, slot));
    if (ok) {
      refresh();
      options.onChanged();
    }
    return ok;
  };
  const reactionsOf = (reactions: ForgeReactionView[], id?: string) => local.changes().reduce((found, change) =>
    change.kind === "reaction" && (change.change.subjectId ?? undefined) === id ? previewPullRequestReactions(found, change.change, viewer()) : found, reactions);
  const detail = computed((): IssueDetailView | undefined => {
    const read = reading.detail();
    if (!read) return undefined;
    const shown = { ...read };
    for (const change of local.changes()) {
      if (change.kind === "state") shown.state = change.state;
      if (change.kind !== "update") continue;
      const { title, body, labels, assignees } = change.change;
      Object.assign(shown, { title: title ?? shown.title, body: body ?? shown.body, labels: labels ?? shown.labels, assignees: assignees ?? shown.assignees });
    }
    return shown;
  });
  const avatars = computed(() => new Map([...reading.detail()?.avatars ?? [], ...abilities()?.avatars ?? []].map(({ login, url }) => [login.toLowerCase(), url])));
  const comments = (read: IssueCommentView[]): IssueCommentView[] => {
    const sending = local.changes().flatMap((change): IssueCommentView[] => {
      if (change.kind !== "comment") return [];
      const arrived = read.some((comment) => !change.known.has(comment.id) && comment.author === viewer() && comment.body === change.body);
      return arrived ? [] : [{ id: sendingID(change.at), author: viewer() ?? null, body: change.body, createdAt: change.at, reactions: [] }];
    });
    return [...read.map((comment) => ({ ...comment, reactions: reactionsOf(comment.reactions, comment.id) })), ...sending];
  };
  const setState = async (state: IssueStateView, after?: Promise<boolean>) => {
    const url = options.url();
    const slot = pressedSlot();
    setIssueOverride(url, state);
    const ok = await local.run({ kind: "state", state }, async () => (!after || await after) && write((target) => issueSetState(target, { state: state.name }), slot));
    if (!ok) dropRowOverride(forgeRowIdentity(url));
  };
  const canSetState = () => allowed() && reading.detail()?.canSetState === true;
  const nextState = () => {
    const value = detail();
    if (!value || !canSetState()) return undefined;
    const states = value.states.filter((state) => state.category !== value.state.category);
    return states.find((state) => state.name === "Completed") ?? states[0];
  };
  const sendComment = async (move: boolean) => {
    const scope = options.scope();
    const original = issueDraft(scope);
    const body = original.trim();
    if (!body || !allowed()) return;
    setIssueDraft(scope, "");
    const slot = pressedSlot();
    const state = move ? nextState() : undefined;
    const known = new Set(reading.detail()?.comments.map(({ id }) => id));
    const posting = local.run({ kind: "comment", body, at: new Date().toISOString(), known }, () => write((target) => issueComment(target, { body }), slot));
    if (state) void setState(state, posting);
    if (!await posting) setIssueDraft(scope, withReturned(original, issueDraft(scope)));
  };
  const candidates = async (query: string) => loadIssueCandidates(options.target(), query);
  return {
    allowed, viewer, detail, comments, reactionsOf, setState, canSetState, nextState, refresh, sendComment,
    timeline: abilities, timelineLoading: timeline.loading, timelineFailed: () => Boolean(timeline.error()),
    avatarOf: (login?: string | null) => login ? avatars().get(login.toLowerCase()) : undefined,
    can: (ability: "canEdit" | "canLabel" | "canAssign" | "canComment") => allowed() && abilities()?.[ability] === true,
    update: (change: IssueUpdateView) => local.run({ kind: "update", change }, () => write((target) => issueUpdate(target, change))),
    react: (change: SetReactionView) => local.run({ kind: "reaction", change }, () => write((target) => issueSetReaction(target, change))),
    labels: async (query: string) => {
      const reply = await candidates(query);
      return { error: reply.error, values: reply.value?.labels.map(labelCandidate) ?? [] };
    },
    people: async (query: string) => {
      const reply = await candidates(query);
      return { error: reply.error, values: reply.value?.people.map((person) => ({ value: person.login, detail: person.name ?? undefined })) ?? [] };
    },
  };
}

export type IssueWrites = ReturnType<typeof useIssueWrites>;
