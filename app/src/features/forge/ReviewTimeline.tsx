import { computed, untracked, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { keptOpen } from "../../lib/kept";
import { task } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { copyText } from "../../shared/feedback";
import { pullRequestReplyToThread } from "../../store/forge";
import { tn } from "../../i18n/format";
import type { PullRequestCheckStatus, PullRequestPanelView, ReviewCheckEventView, ReviewCommentView, ReviewCommitView, ReviewRequestEventView, ReviewThreadView } from "../../store/types";
import { Avatar } from "../../ui/Avatar";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Input } from "../../ui/Input";
import { ContextMenu, MenuItem } from "../../ui/Menu";
import { Chevron, Reveal } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { SelectionArea } from "../../ui/Result";
import { fieldFocus, headingFill, insetCard, noteField } from "../../ui/styles";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { VirtualRows } from "../../ui/VirtualRows";
import { CommitMenu } from "../workbench/CommitMenu";
import { discussionContext } from "./handoff";
import { ageOf, CheckMark, checksState, checksSummary, reviewStatus } from "./PullRequestContent";
import { sendingComment, type PullRequestReview } from "./PullRequestReview";
import { CommentBody, EventLine, TimelineRow, useActivityFilter } from "./Timeline";

const discussionText = ({ comments }: ReviewThreadView) => comments.length === 1
  ? comments[0]?.body ?? "" : comments.map(({ author, body }) => (author ? `${author}: ${body}` : body)).join("\n\n");

const meaningful = (item: ReviewCommentView) =>
  Boolean(item.body.trim() || item.reactions.length || (item.reviewState && item.reviewState !== "COMMENTED"));

function ReviewComment(props: { item: ReviewCommentView; review: PullRequestReview; avatar?: boolean }) {
  const verdict = () => props.item.reviewState && props.item.reviewState !== "COMMENTED" ? reviewStatus(props.item.reviewState) : undefined;
  return <CommentBody testID="pr-review-comment" author={props.item.author} avatarUrl={props.item.avatarUrl} avatar={props.avatar} verdict={verdict()}
    body={props.item.body} createdAt={props.item.createdAt} sending={props.item.id === sendingComment} reactions={props.item.reactions} writable={props.review.writable()}
    react={(content, reacted) => props.review.react({ subjectId: props.item.id, content, reacted })} />;
}

export function ReviewThread(props: { thread: ReviewThreadView; review: PullRequestReview; canResolve: boolean; inline?: boolean }) {
  const expanded = keptOpen(() => `thread ${props.thread.id}`);
  const location = () => props.thread.line ? `${props.thread.path}:${props.thread.line}` : props.thread.path;
  const reply = props.review.replyFor(props.thread.id);
  const send = task(async () => {
    const body = reply()?.trim();
    if (body && await props.review.write((target, head) => pullRequestReplyToThread(target, head, { threadId: props.thread.id, body }), "activity")) reply.set(null);
  });
  const resolve = task(() => props.review.resolve({ threadId: props.thread.id, resolved: !props.thread.resolved }));
  const open = () => !props.thread.resolved || expanded();
  const writing = () => (reply() ?? "").length > 0;
  let field: ViewRef | undefined;
  const shown = pending();
  const answer = () => {
    expanded.set(true);
    shown.frame(() => field?.focus());
  };
  const items = (selected: () => string) => {
    const [answers, resolves] = untracked(() => [props.review.permission(), props.canResolve]);
    return <>
      <If when={answers}><MenuItem icon="reply" label={t("review.reply")} testID="review-thread-reply" onSelect={answer} /></If>
      <If when={resolves}>
        <MenuItem icon="check-circle" label={props.thread.resolved ? t("review.unresolve") : t("review.resolve")} testID="review-thread-resolve"
          disabled={!props.review.writable() || resolve.busy()} onSelect={() => void resolve()} />
      </If>
      <If when={props.review.ask}>
        {(ask) => <MenuItem icon="mention" label={t("files.addToChat")} testID="review-thread-ask" onSelect={() => ask()(discussionContext(props.thread))} />}
      </If>
      <MenuItem icon="copy" label={t("thread.copy")} testID="review-thread-copy" onSelect={() => copyText(selected() || discussionText(props.thread), "message")} />
    </>;
  };
  const body = () => <View class={`min-w-0 ${insetCard}`} testID="pr-review-thread">
    <View class="group h-8 min-w-0 flex-row items-center gap-1.5 pl-2.5 pr-1">
      <If when={props.thread.resolved}><Icon name="check-circle" size={14} tone="success" /></If>
      <View class="min-w-0 flex-1" tooltip={<Tip label={location()} maxWidth={440} />}>
        <Txt size="small" lines={1} shrink ellipsisStart tone="3">{props.inline && !props.thread.resolved ? t("review.threadComments", { count: props.thread.comments.length }) : location()}</Txt>
      </View>
      <If when={props.review.ask}>
        {(ask) => <View class="opacity-0 group-hover:opacity-100 focus-within:opacity-100">
          <IconButton size="small" icon="mention" label={t("files.addToChat")} testID="pr-thread-ask" onPress={() => ask()(discussionContext(props.thread))} />
        </View>}
      </If>
      <If when={props.thread.outdated}><Txt size="small" tone="warning">{t("review.outdated")}</Txt></If>
      <If when={props.thread.resolved}>
        <Button label={t("review.resolved")} trailing={<Chevron open={expanded()} size={12} />} size="small" onPress={() => expanded.update((value) => !value)} />
      </If>
    </View>
    <Reveal open={open()} animate content={
      <View class="gap-2.5 px-2.5 pb-2">
        <Each of={props.thread.comments} key={(item) => item.id}>
          {(item) => <ReviewComment item={item()} review={props.review} avatar />}
        </Each>
        <View class="min-h-7 flex-row items-end gap-1">
          <If when={props.review.permission() || reply() !== null} else={<View class="flex-1" />}>
            <View class={`min-w-0 flex-1 flex-row ${noteField} ${fieldFocus}`}>
              <Input small variant="line" value={reply() ?? ""} placeholder={t("review.reply")} testID="pr-thread-reply" inputRef={(view) => { field = view; }} onChange={reply.set}
                disabled={send.busy()} onShortcutSubmit={() => void send()} />
            </View>
          </If>
          <If when={writing()} else={<>
            <If when={props.review.handoff}>
              <Button size="small" label={t("forge.fixCheck")} disabled={!props.review.canRepair()}
                onPress={() => props.review.fix({ thread: props.thread })} />
            </If>
            <If when={props.canResolve}>
              <Button size="small" label={props.thread.resolved ? t("review.unresolve") : t("review.resolve")} labels={[t("review.unresolve"), t("review.resolve")]}
                disabled={!props.review.writable() || resolve.busy()} onPress={() => void resolve()} />
            </If>
          </>}>
            <Button size="small" variant="solid" label={t("review.reply")} busy={send.busy()}
              disabled={!props.review.writable() || send.busy()} onPress={() => void send()} />
          </If>
        </View>
      </View>
    } />
  </View>;
  return <SelectionArea>{(selected) => <ContextMenu area trigger={body()}>{items(selected)}</ContextMenu>}</SelectionArea>;
}

type Row =
  | { kind: "checks"; time: string; id: string; status: PullRequestCheckStatus; label: string }
  | { kind: "commits"; time: string; id: string; items: ReviewCommitView[] }
  | { kind: "comment"; time: string; id: string; item: ReviewCommentView }
  | { kind: "thread"; time: string; id: string; item: ReviewThreadView }
  | { kind: "request"; time: string; id: string; item: ReviewRequestEventView };

type Filter = "all" | "comments" | "commits";
const filterLabels: Record<Filter, () => string> = {
  all: () => t("pr.activityAll"), comments: () => t("pr.activityComments"), commits: () => t("pr.activityCommits"),
};
const filterKinds: Record<Filter, readonly Row["kind"][]> = {
  all: ["checks", "commits", "comment", "thread", "request"], comments: ["comment", "thread"], commits: ["commits"],
};

const at = (time: string) => Date.parse(time) || 0;

function currentChecks(events: ReviewCheckEventView[], panel: PullRequestPanelView | undefined): Extract<Row, { kind: "checks" }>[] {
  const mine = events.filter((event) => !event.headSha || event.headSha === panel?.headSha);
  const newest = mine.reduce<ReviewCheckEventView | undefined>((found, event) => !found || at(event.at) >= at(found.at) ? event : found, undefined);
  if (!panel?.checks.length || !newest) return [];
  const recovered = panel.checks.length === 1 || mine.every((event) => event.name === newest.name) ? newest.recovered : false;
  return [{ kind: "checks", id: "checks", time: newest.at, status: checksState(panel.checks),
    label: recovered ? t("review.checkRecovered", { name: newest.name }) : checksSummary(panel.checks) }];
}

function groupCommits(rows: Row[]): Row[] {
  const grouped: Row[] = [];
  for (const row of rows) {
    const last = grouped.at(-1);
    if (row.kind === "commits" && last?.kind === "commits") {
      last.items.push(...row.items);
      last.id = row.id;
    }
    else grouped.push(row.kind === "commits" ? { ...row, items: [...row.items] } : row);
  }
  return grouped;
}

function requestLabel(item: ReviewRequestEventView) {
  const actor = item.actor ?? t("pr.unknownAuthor");
  const reviewer = item.reviewer ?? t("review.unknownReviewer");
  return item.requested ? t("review.requestedFrom", { actor, reviewer }) : t("review.requestRemoved", { actor, reviewer });
}

function Commits(props: { id: string; items: ReviewCommitView[]; time: string }) {
  const open = keptOpen(() => `commits ${props.id}`);
  const line = (commit: ReviewCommitView) => <CommitMenu sha={commit.sha} title={commit.title} trigger={
    <View class="h-6 min-w-0 flex-row items-center gap-2">
      <Txt size="small" tone="2" grow shrink lines={1}>{commit.title}</Txt>
      <Txt tone="4" size="code">{commit.sha.slice(0, 7)}</Txt>
    </View>
  } />;
  return <If when={props.items.length > 1} else={
    <CommitMenu sha={props.items[0]?.sha ?? ""} title={props.items[0]?.title ?? ""} trigger={
      <View class="h-8 min-w-0 flex-row items-center gap-2">
        <Txt size="small" tone="2" shrink lines={1}>{props.items[0]?.title}</Txt>
        <Txt size="small" tone="3" tabular>{ageOf(props.time, "ago")}</Txt>
        <View class="flex-1" />
        <Txt tone="4" size="code">{props.items[0]?.sha.slice(0, 7)}</Txt>
      </View>
    } />
  }>
    <View class="group">
      <View class="h-8 flex-row items-center">
        <Pressable shape="fill" label={tn("pr.commitCount", props.items.length)} expanded={open()} testID="pr-commits-toggle" onPress={() => open.update((value) => !value)}>
          <View class={`${headingFill} gap-2`}>
            <Txt size="small" tone="2">{tn("pr.commitCount", props.items.length)}</Txt>
            <Txt size="small" tone="3" tabular>{ageOf(props.time, "ago")}</Txt>
            <View class="opacity-0 group-hover:opacity-100 group-focus-within:opacity-100" classList={{ "opacity-100": open() }}>
              <Chevron open={open()} size={12} />
            </View>
          </View>
        </Pressable>
      </View>
      <Reveal open={open()} animate content={<View class="pb-1.5">
        <Each of={props.items} key={(commit) => commit.sha}>{(commit) => line(commit())}</Each>
      </View>} />
    </View>
  </If>;
}

export const usePullRequestActivityFilter = () => useActivityFilter<Filter, Row["kind"]>(filterLabels, filterKinds);

export function ReviewTimeline(props: {
  review: PullRequestReview; panel?: PullRequestPanelView; canResolve?: boolean; shows: ReturnType<typeof usePullRequestActivityFilter>["shows"];
}) {
  const rows = computed(() => {
    const value = props.review.activityValue();
    const all: Row[] = [
      ...(value?.commits ?? []).map((item): Row => ({ kind: "commits", time: item.committedAt, id: `s-${item.sha}`, items: [item] })),
      ...(value?.comments ?? []).filter(meaningful).map((item): Row => ({ kind: "comment", time: item.createdAt, id: `c-${item.id}`, item })),
      ...(value?.threads ?? []).map((item): Row => ({ kind: "thread", time: item.comments[0]?.createdAt ?? "", id: `t-${item.id}`, item })),
      ...(value?.reviewRequests ?? []).map((item): Row => ({ kind: "request", time: item.createdAt, id: `r-${item.id}`, item })),
      ...currentChecks(value?.checkEvents ?? [], props.panel),
    ];
    return groupCommits(all.filter((row) => props.shows(row.kind)).sort((a, b) => at(b.time) - at(a.time)));
  });
  const last = () => rows().at(-1)?.id;
  type Of<Kind extends Row["kind"]> = () => Extract<Row, { kind: Kind }>;
  type Table = { [Kind in Row["kind"]]: (row: Of<Kind>) => JSX.Element };
  const marks: Table = {
    checks: (row) => <CheckMark status={row().status} size={16} />,
    commits: () => <Icon name="commit" size={16} tone="3" />,
    comment: (row) => <Avatar size={20} name={row().item.author ?? ""} src={row().item.avatarUrl} />,
    thread: () => <Icon name="chat" size={16} tone="3" />,
    request: (row) => <Avatar size={16} name={row().item.actor ?? ""} src={props.review.avatarOf(row().item.actor)} />,
  };
  const bodies: Table = {
    checks: (row) => <EventLine label={row().label} time={row().time} testID="pr-check-run" />,
    commits: (row) => <Commits id={row().id} items={row().items} time={row().time} />,
    comment: (row) => <View class="py-1.5"><ReviewComment item={row().item} review={props.review} /></View>,
    thread: (row) => <View class="py-1"><ReviewThread thread={row().item} review={props.review} canResolve={props.canResolve === true} /></View>,
    request: (row) => <EventLine label={requestLabel(row().item)} time={row().time} />,
  };
  const draw = (table: Table, kind: Row["kind"], row: () => Row): JSX.Element => {
    const as = <Kind extends Row["kind"]>() => row as Of<Kind>;
    const draws: Record<Row["kind"], () => JSX.Element> = {
      checks: () => table.checks(as()), commits: () => table.commits(as()), comment: () => table.comment(as()),
      thread: () => table.thread(as()), request: () => table.request(as()),
    };
    return draws[kind]();
  };
  return <View testID="pr-review-activity">
    <VirtualRows each={rows()} keyExtractor={(row) => row.id} estimatedItemSize={40}>
      {(row) => {
        const { kind } = row();
        return <TimelineRow last={row().id === last()} mark={draw(marks, kind, row)}>{draw(bodies, kind, row)}</TimelineRow>;
      }}
    </VirtualRows>
    <If when={props.review.activityValue()?.eventsTruncated}>
      <View class="pl-10 pt-1"><Txt tone="3" size="small">{t("review.eventsTruncated")}</Txt></View>
    </If>
  </View>;
}
