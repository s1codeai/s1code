import { computed, View, signal } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../lib/reactive";
import { pullRequestReplyToThread, pullRequestSetThreadResolution } from "../../store/forge";
import type { PullRequestCheckStatus, ReviewCheckEventView, ReviewCommentView, ReviewRequestEventView, ReviewThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { Markdown } from "../../ui/Markdown";
import { Txt } from "../../ui/Txt";
import { openWebLink } from "../thread/open";
import { ageOf, reviewStatus } from "./PullRequestContent";
import type { PullRequestReview } from "./PullRequestReview";
import { ReviewInput, ReviewReactions } from "./ReviewFields";

function ReviewComment(props: { item: ReviewCommentView; review: PullRequestReview }) {
  return <View class="gap-1">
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
  const reply = signal<string | null>(null);
  const send = task(async () => {
    const body = reply()?.trim();
    if (body && await props.review.write((target, head) => pullRequestReplyToThread(target, head, { threadId: props.thread.id, body }))) reply.set(null);
  });
  const resolve = task(() => props.review.write((target, head) => pullRequestSetThreadResolution(target, head,
    { threadId: props.thread.id, resolved: !props.thread.resolved })));
  const handoff = (fix: boolean) => {
    const where = props.thread.line ? `${props.thread.path}:${props.thread.line}` : props.thread.path;
    const text = props.thread.comments.map((comment) => comment.body).filter(Boolean).join("\n\n");
    const prompt = fix ? t("review.fixThreadPrompt", { where, text }) : `${where}\n\n${text}`;
    props.review.handoff?.(`${props.review.url()}\n\n${prompt}`);
  };
  return <View class="gap-2 rounded-lg border border-line-1 bg-raised p-2" testID="pr-review-thread">
    <Txt size="small" tone="3">{[props.thread.path, props.thread.line, props.thread.outdated ? t("review.outdated") : null,
      props.thread.resolved ? t("review.resolved") : null].filter(Boolean).join(" · ")}</Txt>
    <Each of={props.thread.comments} key={(item) => item.id}>
      {(item) => <ReviewComment item={item()} review={props.review} />}
    </Each>
    <View class="flex-row flex-wrap gap-1">
      <If when={props.review.permission()}>
        <Button size="small" label={t("review.reply")} disabled={!props.review.writable()} onPress={() => reply.set("")} />
        <If when={props.canResolve}><Button size="small" label={props.thread.resolved ? t("review.unresolve") : t("review.resolve")}
          disabled={!props.review.writable() || resolve.busy()} onPress={() => void resolve()} /></If>
      </If>
      <If when={props.review.handoff}>
        <Button size="small" label={t("review.fixInThread")} onPress={() => handoff(true)} />
        <Button size="small" label={t("review.addToChat")} onPress={() => handoff(false)} />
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

function CheckEvent(props: { item: ReviewCheckEventView }) {
  const label = () => props.item.recovered ? t("review.checkRecovered", { name: props.item.name })
    : checkLabels[props.item.status](props.item.name);
  return <View class="min-w-0 flex-row items-center gap-2">
    <Txt size="small" grow shrink tone={props.item.status === "failure" ? "destructive" : "2"}>{label()}</Txt>
    <Txt size="small" tone="3">{ageOf(props.item.at)}</Txt>
    <If when={props.item.url}>
      {(url) => <IconButton icon="external" label={t("pr.openOnGitHub")} onPress={() => openWebLink(url())} />}
    </If>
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

export function ReviewTimeline(props: { review: PullRequestReview; canResolve?: boolean; summary?: boolean }) {
  const rows = computed(() => {
    const value = props.review.activityValue();
    const timeline = props.summary ? undefined : value;
    return [
      ...(timeline?.commits ?? []).map((item) => ({ kind: "commit" as const, time: item.committedAt, id: `s-${item.sha}`, item })),
      ...(value?.comments ?? []).map((item) => ({ kind: "comment" as const, time: item.createdAt, id: `c-${item.id}`, item })),
      ...(timeline?.threads ?? []).map((item) => ({ kind: "thread" as const, time: item.comments[0]?.createdAt ?? "",
        id: `t-${item.id}`, item })),
      ...(timeline?.reviewRequests ?? []).map((item) => ({ kind: "request" as const, time: item.createdAt, id: `r-${item.id}`, item })),
      ...(timeline?.checkEvents ?? []).map((item) => ({ kind: "check" as const, time: item.at, id: `k-${item.id}-${item.status}`, item })),
    ].sort((a, b) => (Date.parse(b.time) || 0) - (Date.parse(a.time) || 0));
  });
  return <View class="gap-2" testID="pr-review-activity">
    <Txt size="small" weight="medium">{props.summary ? t("pr.reviews") : t("issue.activity")}</Txt>
    <If when={props.summary ? props.review.activityValue() : null}>
      {(value) => <ReviewReactions values={value().reactions} allowed={props.review.writable()}
        save={(content, reacted) => props.review.react({ content, reacted })} />}
    </If>
    <Each of={rows()} key={(row) => row.id}>
      {(row) => {
        const content = {
          check: () => { const value = row(); return value.kind === "check" ? <CheckEvent item={value.item} /> : <></>; },
          request: () => { const value = row(); return value.kind === "request" ? <RequestEvent item={value.item} /> : <></>; },
          comment: () => { const value = row(); return value.kind === "comment" ? <ReviewComment item={value.item} review={props.review} /> : <></>; },
          thread: () => { const value = row(); return value.kind === "thread" ? <ReviewThread thread={value.item} review={props.review}
            canResolve={props.canResolve === true} /> : <></>; },
          commit: () => {
            const value = row();
            return value.kind === "commit" ? <View class="gap-0.5">
              <Txt weight="medium" size="small">{value.item.title}</Txt>
              <Txt tone="3" size="small">{[value.item.sha.slice(0, 7), value.item.author, ageOf(value.time)].filter(Boolean).join(" · ")}</Txt>
            </View> : <></>;
          },
        };
        return <View class="gap-1 border-b border-line-1 pb-2">{content[row().kind]()}</View>;
      }}
    </Each>
    <If when={!props.summary && props.review.activityValue()?.eventsTruncated}>
      <Txt tone="3" size="small">{t("review.eventsTruncated")}</Txt>
    </If>
  </View>;
}
