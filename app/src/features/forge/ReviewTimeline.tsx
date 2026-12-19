import { computed, View, signal, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../lib/reactive";
import { pullRequestReplyToThread, pullRequestSetThreadResolution } from "../../store/forge";
import type { PullRequestCheckStatus, ReviewCheckEventView, ReviewCommentView, ReviewRequestEventView, ReviewThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { Menu, MenuItem, MenuTrigger } from "../../ui/Menu";
import { Markdown } from "../../ui/Markdown";
import { Txt } from "../../ui/Txt";
import { VirtualRows } from "../../ui/VirtualRows";
import { openWebLink } from "../thread/open";
import { discussionContext } from "./handoff";
import { ageOf, reviewStatus } from "./PullRequestContent";
import type { PullRequestReview } from "./PullRequestReview";
import { ReviewSection } from "./ReviewSection";
import { ReviewInput, ReviewReactions } from "./ReviewFields";

function meaningful(item: ReviewCommentView) {
  return Boolean(item.body.trim() || item.reactions.length || (item.reviewState && item.reviewState !== "COMMENTED"));
}

function ReviewComment(props: { item: ReviewCommentView; review: PullRequestReview }) {
  return <View class="group relative gap-1 rounded-(--radius-box) border border-line-1 bg-raised p-2" testID="pr-review-comment">
    <Txt size="small" tone="3">
      {[props.item.author ?? t("pr.unknownAuthor"), props.item.reviewState ? reviewStatus(props.item.reviewState) : null,
        ageOf(props.item.createdAt)].filter(Boolean).join(" · ")}
    </Txt>
    <If when={props.item.body}><Markdown text={props.item.body} size="small" onLinkPress={openWebLink} /></If>
    <ReviewReactions values={props.item.reactions} allowed={props.review.writable()}
      save={(content, reacted) => props.review.react({ subjectId: props.item.id, content, reacted })} />
  </View>;
}

export function ReviewThread(props: { thread: ReviewThreadView; review: PullRequestReview; canResolve: boolean }) {
  const expanded = signal(false);
  const location = () => props.thread.line ? `${props.thread.path}:${props.thread.line}` : props.thread.path;
  const reply = props.review.replyFor(props.thread.id);
  const send = task(async () => {
    const body = reply()?.trim();
    if (body && await props.review.write((target, head) => pullRequestReplyToThread(target, head, { threadId: props.thread.id, body }))) reply.set(null);
  });
  const resolve = task(() => props.review.write((target, head) => pullRequestSetThreadResolution(target, head,
    { threadId: props.thread.id, resolved: !props.thread.resolved })));
  return <View class="group relative gap-2 rounded-(--radius-box) border border-line-1 bg-raised p-2" testID="pr-review-thread">
    <If when={!props.thread.resolved || expanded()} else={
      <Button label={t("forge.resolvedAt", { path: location() })} icon="chevron-right" size="small" wrap
        onPress={() => expanded.set(true)} />
    }>
      <Txt size="code" lines={1} shrink tone="3">{location()}</Txt>
      <If when={props.thread.resolved}><Button label={t("review.resolved")} icon="chevron-down" size="small" onPress={() => expanded.set(false)} /></If>
      <If when={props.thread.outdated}><Txt size="small" tone="warning">{t("review.outdated")}</Txt></If>
      <Each of={props.thread.comments} key={(item) => item.id}>
        {(item) => <ReviewComment item={item()} review={props.review} />}
      </Each>
    </If>
    <View class="flex-row flex-wrap gap-1">
      <If when={props.review.permission()}>
        <If when={!props.thread.resolved || expanded()}><Button size="small" label={t("review.reply")} disabled={!props.review.writable()} onPress={() => reply.set("")} /></If>
        <If when={props.canResolve}><Button size="small" label={props.thread.resolved ? t("review.unresolve") : t("review.resolve")}
          disabled={!props.review.writable() || resolve.busy()} onPress={() => void resolve()} /></If>
      </If>
      <If when={props.review.handoff && (!props.thread.resolved || expanded())}>
        <Button size="small" label={t("review.fixInThread")} disabled={!props.review.canRepair()} onPress={() => props.review.repair({ thread: props.thread })} />
        <Button size="small" label={t("review.addToChat")} onPress={() => props.review.handoff?.(discussionContext(props.thread))} />
      </If>
    </View>
    <If when={reply() !== null}>
      <ReviewInput value={reply() ?? ""} label={t("review.reply")} testID="pr-thread-reply" onEdit={reply.set}
        disabled={send.busy()} submit={() => void send()} />
      <View class="flex-row gap-1">
        <Button size="small" label={t("common.cancel")} onPress={() => reply.set(null)} />
        <Button size="small" variant="solid" label={t("review.reply")} disabled={!reply()?.trim() || send.busy()}
          onPress={() => void send()} />
      </View>
    </If>
  </View>;
}

const checkLabels: Record<PullRequestCheckStatus, (name: string) => string> = {
  pending: (name) => t("review.checkStarted", { name }),
  success: (name) => t("review.checkPassed", { name }),
  failure: (name) => t("review.checkFailed", { name }),
  actionRequired: (name) => t("review.checkNeedsAction", { name }),
  skipped: (name) => t("review.checkSkipped", { name }),
  neutral: (name) => t("review.checkNeutral", { name }),
  cancelled: (name) => t("review.checkCancelled", { name }),
};

function checkGroups(events: ReviewCheckEventView[]) {
  const groups = new Map<string, { id: string; time: string; run: string; events: ReviewCheckEventView[] }>();
  const ordered = events.slice().sort((a, b) => Date.parse(b.at) - Date.parse(a.at));
  for (const event of ordered) {
    const run = event.url?.match(/\/runs\/(\d+)/)?.[1] ?? event.id;
    const id = JSON.stringify([event.headSha, event.suiteId, run]);
    const group = groups.get(id);
    if (group) group.events.push(event);
    else groups.set(id, { id, time: event.at, run, events: [event] });
  }
  return [...groups.values()];
}

function CheckGroup(props: { group: ReturnType<typeof checkGroups>[number] }) {
  const source = () => [props.group.events[0]?.headSha?.slice(0, 8), props.group.run.slice(-10)].filter(Boolean).join(" · ");
  return <View class="min-w-0 gap-1" testID="pr-check-run">
    <Txt size="small" tone="3">{source()}</Txt>
    <Each of={props.group.events} key={(event) => event.id + event.status}>
      {(item) => <View class="min-w-0 flex-row items-center gap-2">
        <Txt size="small" grow shrink tone={item().status === "failure" ? "destructive" : "2"}>
          {item().recovered ? t("review.checkRecovered", { name: item().name }) : checkLabels[item().status](item().name)}
        </Txt>
        <Txt size="small" tone="3">{ageOf(item().at)}</Txt>
        <If when={item().url}>
          {(url) => <IconButton icon="external" label={t("pr.openOnGitHub")} onPress={() => openWebLink(url())} />}
        </If>
      </View>}
    </Each>
  </View>;
}

function RequestEvent(props: { item: ReviewRequestEventView }) {
  const label = () => {
    const actor = props.item.actor ?? t("pr.unknownAuthor");
    const reviewer = props.item.reviewer ?? t("review.unknownReviewer");
    return props.item.requested ? t("review.requestedFrom", { actor, reviewer }) : t("review.requestRemoved", { actor, reviewer });
  };
  return <View class="min-w-0 flex-row items-center gap-2">
    <Txt size="small" grow shrink tone="2">{label()}</Txt>
    <Txt size="small" tone="3">{ageOf(props.item.createdAt)}</Txt>
  </View>;
}

export function ReviewTimeline(props: {
  review: PullRequestReview; canResolve?: boolean; summary?: boolean;
  postedId?: string; revealPosted?: (row: ViewRef) => void;
}) {
  const order = signal<"newest" | "oldest">("newest");
  const filter = signal<"all" | "comments" | "unresolved">("all");
  const expanded = signal(true);
  const unresolved = computed(() => props.review.activityValue()?.threads.filter((thread) => !thread.resolved).length ?? 0);
  const comments = computed(() => (props.review.activityValue()?.comments ?? []).filter(meaningful));
  const commentCount = () => comments().length + (props.review.activityValue()?.threads.length ?? 0);
  const events = computed(() => {
    const value = props.review.activityValue();
    const timeline = props.summary ? undefined : value;
    return [
      ...(timeline?.commits ?? []).map((item) => ({ kind: "commit" as const, time: item.committedAt, id: `s-${item.sha}`, item })),
      ...comments().map((item) => ({ kind: "comment" as const, time: item.createdAt, id: `c-${item.id}`, item })),
      ...(value?.threads ?? []).map((item) => ({ kind: "thread" as const, time: item.comments[0]?.createdAt ?? "",
        id: `t-${item.id}`, item })),
      ...(timeline?.reviewRequests ?? []).map((item) => ({ kind: "request" as const, time: item.createdAt, id: `r-${item.id}`, item })),
      ...checkGroups(timeline?.checkEvents ?? []).map((item) => ({ kind: "check" as const, time: item.time, id: `k-${item.id}`, item })),
    ].map(row => ({ ...row, timestamp: Date.parse(row.time) || 0 }));
  });
  const rows = computed(() => {
    const shown = props.summary ? filter() : "all";
    const direction = order() === "newest" ? 1 : -1;
    return events().filter(row => shown === "all" ||
      (shown === "comments" ? row.kind === "comment" : row.kind === "thread" && !row.item.resolved))
      .sort((a, b) => (b.timestamp - a.timestamp) * direction);
  });
  const posted = computed(() => {
    if (!props.postedId) return undefined;
    const index = rows().findIndex((row) => row.id === `c-${props.postedId}`);
    return index >= 0 ? index : undefined;
  });
  const contents = () => <View class="group relative gap-2">
    <If when={props.summary && unresolved()}><Txt size="small" tone="warning">{t("forge.unresolvedCount", { count: unresolved() })}</Txt></If>
    <If when={props.summary ? props.review.activityValue() : null}>
      {(value) => <ReviewReactions values={value().reactions} allowed={props.review.writable()}
        save={(content, reacted) => props.review.react({ content, reacted })} />}
    </If>
    <VirtualRows each={rows()} keyExtractor={(row) => row.id} estimatedItemSize={88} contentClass="gap-2" initialScrollIndex={posted()}>
      {(row) => {
        type Row = ReturnType<typeof rows>[number];
        const as = <Kind extends Row["kind"]>() => row() as Extract<Row, { kind: Kind }>;
        const content = {
          check: () => <CheckGroup group={as<"check">().item} />,
          request: () => <RequestEvent item={as<"request">().item} />,
          comment: () => <ReviewComment item={as<"comment">().item} review={props.review} />,
          thread: () => <ReviewThread thread={as<"thread">().item} review={props.review} canResolve={props.canResolve === true} />,
          commit: () => {
            const value = () => as<"commit">().item;
            return <View class="gap-0.5">
              <Txt weight="medium" size="small">{value().title}</Txt>
              <Txt tone="3" size="small">{[value().sha.slice(0, 7), value().author, ageOf(row().time)].filter(Boolean).join(" · ")}</Txt>
            </View>;
          },
        };
        let view: ViewRef | undefined;
        return <View class="gap-1" ref={(ref) => { view = ref; }} onLayout={() => {
          if (view && row().kind === "comment" && row().id === `c-${props.postedId}`) props.revealPosted?.(view);
        }}>{content[row().kind]()}</View>;
      }}
    </VirtualRows>
    <If when={!props.summary && props.review.activityValue()?.eventsTruncated}>
      <Txt tone="3" size="small">{t("review.eventsTruncated")}</Txt>
    </If>
  </View>;
  const filterLabels = {
    all: () => t("forge.all"), comments: () => t("forge.commentsOnly"), unresolved: () => t("forge.unresolvedOnly"),
  };
  const filters = ["all", "comments", "unresolved"] as const;
  return <ReviewSection label={props.summary ? t("forge.commentsCount", { count: commentCount() }) : t("issue.activity")}
    testID="pr-review-activity" open={expanded()} toggle={() => expanded.update((value) => !value)}
    actions={<View class="flex-row items-center gap-1">
      <If when={props.summary}>
        <Menu label={t("forge.filterComments")} width="compact" align="end"
          trigger={<MenuTrigger variant="control" icon="filter" label={t("forge.filterComments")} />}>
          <Each of={filters} key={(value) => value}>{(value) => <MenuItem compact label={filterLabels[value()]()}
            checkable checked={filter() === value()} onSelect={() => filter.set(value())} />}</Each>
        </Menu>
      </If>
      <Button size="small" icon={order() === "newest" ? "arrow-down" : "arrow-up"}
        label={order() === "newest" ? t("forge.newest") : t("forge.oldestFirst")}
        onPress={() => order.set(order() === "newest" ? "oldest" : "newest")} />
    </View>}>
    {contents()}
  </ReviewSection>;
}
