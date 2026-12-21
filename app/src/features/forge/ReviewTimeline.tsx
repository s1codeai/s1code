import { computed, View, signal, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../lib/reactive";
import { pullRequestReplyToThread } from "../../store/forge";
import type { PullRequestCheckStatus, ReviewCheckEventView, ReviewCommentView, ReviewRequestEventView, ReviewThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { ContextMenu, MenuItem } from "../../ui/Menu";
import { Markdown } from "../../ui/Markdown";
import { Txt } from "../../ui/Txt";
import { VirtualRows } from "../../ui/VirtualRows";
import { openWebLink } from "../thread/open";
import { discussionContext } from "./handoff";
import { ageOf, reviewStatus } from "./PullRequestContent";
import type { PullRequestReview } from "./PullRequestReview";
import { ReviewInput, ReviewReactions } from "./ReviewFields";

function meaningful(item: ReviewCommentView) {
  return Boolean(item.body.trim() || item.reactions.length || (item.reviewState && item.reviewState !== "COMMENTED"));
}

function ReviewComment(props: { item: ReviewCommentView; review: PullRequestReview }) {
  return <View class="group relative gap-1 py-0.5" testID="pr-review-comment">
    <View class="min-w-0 flex-row items-center gap-1.5">
      <Txt size="small" weight="medium" lines={1} shrink>{props.item.author ?? t("pr.unknownAuthor")}</Txt>
      <Txt size="small" tone="3" lines={1} grow shrink>{props.item.reviewState ? reviewStatus(props.item.reviewState) : ""}</Txt>
      <Txt size="small" tone="3" tabular>{ageOf(props.item.createdAt)}</Txt>
    </View>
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
  const resolve = task(() => props.review.resolve({ threadId: props.thread.id, resolved: !props.thread.resolved }));
  const body = () => <View class="group relative gap-1" testID="pr-review-thread">
    <If when={!props.thread.resolved || expanded()} else={
      <Button label={t("forge.resolvedAt", { path: location() })} icon="chevron-right" size="small" wrap
        onPress={() => expanded.set(true)} />
    }>
      <View class="gap-1 rounded-(--radius-box) border border-line-1 px-2 py-1.5">
        <View class="min-w-0 flex-row items-center gap-1">
          <Txt size="code" lines={1} grow shrink tone="3">{location()}</Txt>
          <If when={props.thread.resolved}>
            <Button label={t("review.resolved")} icon="chevron-down" size="small" onPress={() => expanded.set(false)} />
          </If>

        </View>
        <If when={props.thread.outdated}><Txt size="small" tone="warning">{t("review.outdated")}</Txt></If>
        <Each of={props.thread.comments} key={(item) => item.id}>
          {(item) => <ReviewComment item={item()} review={props.review} />}
        </Each>
        <View class="flex-row items-center gap-1">
          <If when={props.review.permission() || reply() !== null}>
            <View class="min-w-0 flex-1">
              <ReviewInput value={reply() ?? ""} label={t("review.reply")} testID="pr-thread-reply" onEdit={reply.set}
                disabled={send.busy()} submit={() => void send()} />
            </View>
            <If when={reply()?.trim()}>
              <Button size="small" variant="solid" label={t("review.reply")} busy={send.busy()}
                disabled={!props.review.writable() || send.busy()} onPress={() => void send()} />
            </If>
          </If>
          <If when={props.canResolve}>
            <Button size="small" variant="outline" label={props.thread.resolved ? t("review.unresolve") : t("review.resolve")}
              disabled={!props.review.writable() || resolve.busy()} onPress={() => void resolve()} />
          </If>
          <If when={props.review.handoff}>
            <Button size="small" icon="chat" label={t("forge.fixCheck")} disabled={!props.review.canRepair()}
              onPress={() => props.review.repair({ thread: props.thread })} />
          </If>
        </View>
      </View>
    </If>
  </View>;
  return <If when={props.review.handoff} else={body()}>
    <ContextMenu trigger={body()}>
      <MenuItem label={t("review.addToChat")} onSelect={() => props.review.handoff?.(discussionContext(props.thread))} />
    </ContextMenu>
  </If>;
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

function latestChecks(events: ReviewCheckEventView[]) {
  const latest = new Map<string, ReviewCheckEventView>();
  for (const event of events) {
    const key = JSON.stringify([event.headSha, event.name]);
    const previous = latest.get(key);
    if (!previous || Date.parse(event.at) >= Date.parse(previous.at)) latest.set(key, event);
  }
  return [...latest.values()];
}

function CheckEvent(props: { item: ReviewCheckEventView }) {
  const label = () => props.item.recovered ? t("review.checkRecovered", { name: props.item.name })
    : checkLabels[props.item.status](props.item.name);
  return <View class="min-w-0 flex-row items-center gap-2" testID="pr-check-run">
    <Txt size="small" grow shrink tone={props.item.status === "failure" ? "destructive" : "2"}>{label()}</Txt>
    <Txt size="small" tone="3" tabular>{ageOf(props.item.at)}</Txt>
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
  review: PullRequestReview; canResolve?: boolean;
  postedId?: string; revealPosted?: (row: ViewRef) => void;
}) {
  const rows = computed(() => {
    const value = props.review.activityValue();
    return [
      ...(value?.commits ?? []).map((item) => ({ kind: "commit" as const, time: item.committedAt, id: `s-${item.sha}`, item })),
      ...(value?.comments ?? []).filter(meaningful).map((item) => ({ kind: "comment" as const, time: item.createdAt, id: `c-${item.id}`, item })),
      ...(value?.threads ?? []).map((item) => ({ kind: "thread" as const, time: item.comments[0]?.createdAt ?? "", id: `t-${item.id}`, item })),
      ...(value?.reviewRequests ?? []).map((item) => ({ kind: "request" as const, time: item.createdAt, id: `r-${item.id}`, item })),
      ...latestChecks(value?.checkEvents ?? []).map((item) => ({ kind: "check" as const, time: item.at, id: `k-${item.id}`, item })),
    ].sort((a, b) => (Date.parse(b.time) || 0) - (Date.parse(a.time) || 0));
  });
  const posted = computed(() => {
    if (!props.postedId) return undefined;
    const index = rows().findIndex((row) => row.id === `c-${props.postedId}`);
    return index >= 0 ? index : undefined;
  });
  return <View class="gap-1" testID="pr-review-activity">
    <If when={props.review.activityValue()}>
      {(value) => <ReviewReactions values={value().reactions} allowed={props.review.writable()}
        save={(content, reacted) => props.review.react({ content, reacted })} />}
    </If>
    <VirtualRows each={rows()} keyExtractor={(row) => row.id} estimatedItemSize={56} initialScrollIndex={posted()}>
      {(row) => {
        type Row = ReturnType<typeof rows>[number];
        const as = <Kind extends Row["kind"]>() => row() as Extract<Row, { kind: Kind }>;
        const content = {
          check: () => <CheckEvent item={as<"check">().item} />,
          request: () => <RequestEvent item={as<"request">().item} />,
          comment: () => <ReviewComment item={as<"comment">().item} review={props.review} />,
          thread: () => <ReviewThread thread={as<"thread">().item} review={props.review} canResolve={props.canResolve === true} />,
          commit: () => {
            const value = () => as<"commit">().item;
            return <View class="min-w-0 flex-row items-center gap-1.5">
              <Txt size="small" grow shrink lines={1}>{value().title}</Txt>
              <Txt tone="3" size="code">{value().sha.slice(0, 7)}</Txt>
              <Txt tone="3" size="small" tabular>{ageOf(row().time)}</Txt>
            </View>;
          },
        };
        const marks = { check: "check-circle", request: "agent", comment: "chat", thread: "chat", commit: "commit" } as const;
        let view: ViewRef | undefined;
        return <View class="min-w-0 flex-row gap-1.5" ref={(ref) => { view = ref; }} onLayout={() => {
          if (view && row().kind === "comment" && row().id === `c-${props.postedId}`) props.revealPosted?.(view);
        }}>
          <View class="relative w-4 shrink-0 items-center">
            <View class="absolute inset-y-0 left-[7px] w-px bg-line-1" />
            <View class="bg-surface-1"><Icon name={marks[row().kind]} size={16} tone="3" /></View>
          </View>
          <View class="min-w-0 flex-1 pb-2">{content[row().kind]()}</View>
        </View>;
      }}
    </VirtualRows>
    <If when={props.review.activityValue()?.eventsTruncated}>
      <Txt tone="3" size="small">{t("review.eventsTruncated")}</Txt>
    </If>
  </View>;
}
