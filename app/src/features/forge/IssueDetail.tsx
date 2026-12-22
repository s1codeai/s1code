import { computed, openUrl, Scroll, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { snapshotResource } from "../../lib/snapshot";
import { recentIssue, issueSetState } from "../../store/forge";
import { copyText } from "../../shared/feedback";
import { isOnline } from "../../store/session";
import type { ForgeTargetView, IssueEventKind, IssueCommentsLoad, IssueDetailView, IssueFailure, IssueLoad,
  IssuePullRequestView, IssueStateView } from "../../store/types";
import { Button } from "../../ui/Button";
import { prState, pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Markdown } from "../../ui/Markdown";
import { Menu, MenuIconTrigger, MenuItem, MenuTrigger } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { VirtualRows } from "../../ui/VirtualRows";
import { errorStatus, StatusLine } from "../../ui/Status";
import { issueError } from "../thread/Issues";
import { openWebLink } from "../thread/open";
import { ageOf } from "./PullRequestContent";
import { IssueComposer, useIssueWrites, type IssueWrites } from "./IssueWrites";
import { ReviewEdit, ReviewPicker, ReviewReactions } from "./ReviewFields";
import { pausedUntil } from "./failures";
import { reviewWrite } from "./writes";
import { issueStatus } from "./IssueStatus";
import { reviewEntryKey } from "./targets";
import { scrollbarTheme } from "../../ui/scrollbar";
import { RefreshButton } from "../../ui/RefreshButton";
import { delayedSkeleton, ReadFailure, ReadSkeleton } from "./ReadStates";

const stateLabels: Partial<Record<string, () => string>> = {
  Open: () => t("pr.open"),
  Closed: () => t("pr.closed"),
  Completed: () => t("issue.completed"),
  "Not planned": () => t("issue.notPlanned"),
  Duplicate: () => t("issue.duplicate"),
};

export const issueStateName = (state: IssueStateView) => stateLabels[state.name]?.() ?? state.name;

function openWeb(url: string) {
  if (/^https?:\/\//i.test(url)) void openUrl(url);
}

type CommentsLoader = (cursor: string) => Promise<IssueCommentsLoad>;

const eventLabels: Record<IssueEventKind, () => string> = {
  closed: () => t("review.eventClosed"), reopened: () => t("review.eventReopened"),
  labeled: () => t("review.eventLabeled"), unlabeled: () => t("review.eventUnlabeled"),
  assigned: () => t("review.eventAssigned"), unassigned: () => t("review.eventUnassigned"),
  renamed: () => t("review.eventRenamed"), referenced: () => t("review.eventReferenced"),
};

function IssueBody(props: { detail: IssueDetailView; writes: IssueWrites; loadOlder: CommentsLoader; refreshing: boolean; onPullRequest: (pr: IssuePullRequestView) => void }) {
  const older = signal<IssueCommentsLoad | null>(null);
  const error = signal<IssueFailure | null>(null);
  const comments = () => [...(older()?.comments ?? []), ...props.detail.comments];
  const remote = () => props.writes.timeline()?.value;
  const entries = computed(() => [
    ...comments().map((comment) => ({ kind: "comment" as const, id: `comment-${comment.id}`, time: comment.createdAt, comment })),
    ...(remote()?.events ?? []).map((event) => ({ kind: "event" as const, id: `event-${event.id}`, time: event.createdAt, event })),
  ].sort((a, b) => Date.parse(a.time) - Date.parse(b.time)));
  const cursor = () => older() ? older()?.nextCursor : props.detail.commentsCursor;
  watch(() => props.detail, () => {
    older.set(null);
    error.set(null);
  });
  const load = task(async () => {
    const before = cursor();
    if (!before || props.refreshing) return;
    const seed = props.detail;
    const page = await props.loadOlder(before).catch(() => null);
    if (props.detail !== seed || props.refreshing) return;
    if (!page || page.error) {
      error.set(page?.error ?? "failed");
      return;
    }
    const seen = new Set(comments().map((comment) => comment.id));
    const fresh = page.comments.filter((comment) => {
      if (seen.has(comment.id)) return false;
      seen.add(comment.id);
      return true;
    });
    error.set(null);
    older.set({ ...page, comments: [...fresh, ...(older()?.comments ?? [])] });
  });
  return (
    <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 flex-1" contentClass="gap-4 px-4 py-3">
      <ReviewEdit label={t("pr.description")} value={props.detail.body} testID="issue-description-input" multiline
        allowed={props.writes.allowed() && remote()?.canEdit === true} save={(body) => props.writes.update({ body })}>
        <If when={props.detail.body} else={<Txt size="small" tone="3">{t("pr.noDescription")}</Txt>}>
          {(body) => <Markdown text={body()} onLinkPress={openWebLink} testID="issue-description" />}
        </If>
      </ReviewEdit>
      <If when={remote()}>
        {(timeline) => <View class="group relative min-h-6">
          <ReviewReactions values={timeline().reactions} allowed={props.writes.allowed() && timeline().canComment}
            save={(content, reacted) => props.writes.react({ content, reacted })} />
        </View>}
      </If>
      <If when={props.detail.labels.length || remote()?.canLabel}>
        <ReviewPicker label={t("issue.labels")} values={props.detail.labels} colors={props.detail.labelColors} testID="issue-labels" icon="tag"
          allowed={props.writes.allowed() && remote()?.canLabel === true} load={props.writes.labels}
          save={(labels) => props.writes.update({ labels })} />
      </If>
      <If when={props.detail.assignees.length || remote()?.canAssign}>
        <ReviewPicker label={t("issue.assignees")} values={props.detail.assignees} testID="issue-assignees" icon="agent" loading={t("forge.loadingPeople")}
          allowed={props.writes.allowed() && remote()?.canAssign === true} load={props.writes.people}
          save={(assignees) => props.writes.update({ assignees })} />
      </If>
      <If when={props.detail.linkedPullRequests.length}>
        <View class="gap-1 border-t border-line-1 pt-3">
          <Txt weight="medium" size="small">{t("issue.linkedPullRequests")}</Txt>
          <Each of={props.detail.linkedPullRequests} key={(pr) => pr.url}>
            {(pr) => <View class="min-w-0 flex-row items-center gap-1"><Pressable shape="fill" label={pr().title} onPress={() => props.onPullRequest(pr())}>
              <View class="min-w-0 flex-row items-center gap-2 py-1">
                <Icon name={pullRequestIcon(pr())} size={14} tone={pullRequestTone({ state: pr().state, isDraft: false })} />
                <View class="min-w-0 flex-1 gap-0.5">
                  <Txt tone="2" size="small" lines={1}>{pr().title}</Txt>
                  <Txt tone="3" size="small" lines={1}>{[prState({ state: pr().state, isDraft: false }),
                    pr().closesIssue ? t("issue.closing") : t("issue.mentioned")].join(" · ")}</Txt>
                </View>
              </View>
            </Pressable>
              <IconButton size={24} icon="external" label={t("pr.openOnGitHub")} onPress={() => openWeb(pr().url)} />
            </View>}
          </Each>
        </View>
      </If>
      <View class="gap-2 border-t border-line-1 pt-3">
          <View class="min-w-0 flex-row flex-wrap items-center justify-between gap-1">
            <Txt weight="medium" size="small">{t("issue.activity")}</Txt>
            <Txt size="small" tone="3">{t("forge.issueActivityCount", { comments: props.detail.commentCount, events: remote()?.events.length ?? 0 })}</Txt>
          </View>
          <If when={cursor()}>
            <Button label={t("issue.loadOlder")} busy={load.busy()} disabled={props.refreshing || load.busy()}
              testID="issue-load-older" onPress={() => void load()} />
          </If>
          <If when={error()}>{(reason) => <StatusLine status={errorStatus(issueError(reason()))} multiline />}</If>
          <If when={props.detail.commentsTruncated && !props.detail.commentsCursor}>
            <Txt tone="3" size="small">{t("issue.commentsTruncated")}</Txt>
          </If>
          <If when={!entries().length && !props.detail.commentsTruncated}>
            <Txt size="small" tone="3">{t("issue.noActivity")}</Txt>
          </If>
          <VirtualRows each={entries()} keyExtractor={(entry) => entry.id} estimatedItemSize={84} contentClass="gap-2">
            {(entry) => {
              const comment = () => { const item = entry(); return item.kind === "comment" ? item.comment : null; };
              const event = () => { const item = entry(); return item.kind === "event" ? item.event : null; };
              return <If when={comment()} else={
                <If when={event()}>{(value) => <View class="flex-row items-center gap-2">
                  <Icon name="info" size={14} tone="3" />
                  <Txt tone="3" size="small" shrink>{[value().actor, eventLabels[value().kind](), value().detail, ageOf(value().createdAt)].filter(Boolean).join(" · ")}</Txt>
                  <If when={value().url}>{(url) => <IconButton icon="external" label={t("pr.openOnGitHub")}
                    onPress={() => openWebLink(url())} />}</If>
                </View>}</If>
              }>
                {(value) => <View class="group relative gap-1.5 border-b border-line-1 pb-2">
                  <Txt tone="2" size="small" weight="medium">{[value().author ?? t("pr.unknownAuthor"), ageOf(value().createdAt)].filter(Boolean).join(" · ")}</Txt>
                  <Markdown text={value().body} size="small" onLinkPress={openWebLink} />
                  <ReviewReactions values={value().reactions} allowed={props.writes.allowed() && remote()?.canComment === true}
                    save={(content, reacted) => props.writes.react({ subjectId: value().id, content, reacted })} />
                </View>}
              </If>;
            }}
          </VirtualRows>
      </View>
    </Scroll>
  );
}

class IssueReadError extends Error {
  readonly reason: IssueFailure;

  readonly retryAt?: number | null;
  constructor(reason: IssueFailure, retryAt?: number | null) {
    super(reason);
    this.reason = reason;
    this.retryAt = retryAt;
  }
}

export function useIssueRead(query: () => string | null, read: (key: string) => Promise<IssueLoad>) {
  const data = snapshotResource(query, recentIssue, async (key) => {
    const result = await read(key);
    if (!result.detail) throw new IssueReadError(result.error ?? "failed", result.retryAt);
    return result;
  });
  const failure = (): IssueFailure | null => {
    const error = data.error();
    if (error instanceof IssueReadError) return error.reason;
    return error ? "failed" : null;
  };
  const detail = () => {
    const reason = failure();
    if (reason && reason !== "rateLimited" && reason !== "disconnected" && reason !== "failed") return undefined;
    return data()?.detail ?? undefined;
  };
  const retryAt = () => {
    const error = data.error();
    return error instanceof IssueReadError ? error.retryAt : null;
  };
  const held = computed<{ result: IssueLoad; at: number } | undefined>((previous) => {
    const result = data();
    if (!result?.detail) return previous;
    return previous?.result === result ? previous : { result, at: Date.now() };
  });
  const staleSince = () => {
    const saved = held();
    return data.error() && detail() ? saved?.at ?? null : null;
  };
  return { detail, failure, retryAt, staleSince, loading: data.loading, refetch: data.refetch };
}


type IssueDetailState = {
  detail: () => IssueDetailView | undefined;
  refreshing: () => boolean;
  refresh: () => void;
};

export type IssueDetailSlots = {
  actions?: (state: IssueDetailState) => JSX.Element;
  menu?: (state: IssueDetailState) => JSX.Element;
  composer?: (state: IssueDetailState) => JSX.Element;
};

export function IssueDetail(props: {
  envId: string;
  target: ForgeTargetView;
  url: string;
  reference: string;
  title?: string;
  updatedAt?: string;
  readKey: () => string;
  read: (key: string) => Promise<IssueLoad>;
  loadOlder: CommentsLoader;
  writable?: boolean;
  onStateChanged?: () => void;
  onBack?: () => void;
  onCollapse?: () => void;
  onPullRequest: (pr: IssuePullRequestView) => void;
  slots?: IssueDetailSlots;
}) {
  const online = () => isOnline(props.envId);
  const key = computed(() => online() ? props.readKey() : null);
  const data = useIssueRead(key, props.read);
  const detail = data.detail;
  const refresh = () => {
    data.refetch();
    writes.timeline.refetch();
    props.onStateChanged?.();
  };
  const writes = useIssueWrites(() => props.target, key, () => props.writable === true && !data.failure(), refresh);
  const changeState = task(async (state: IssueStateView) => {
    if (!props.writable || !detail()?.canSetState || state.name === detail()?.state.name) return;
    if (await reviewWrite(() => issueSetState(props.target, { state: state.name }))) refresh();
  });
  const refreshing = () => data.loading() || changeState.busy();
  const otherStates = () => detail()?.states.filter((state) => state.name !== detail()?.state.name) ?? [];
  const canSetState = () => props.writable && detail()?.canSetState && !data.failure() && otherStates().length > 0;
  const state = { detail, refreshing, refresh };
  const unavailable = () => {
    if (!online()) return t("issue.offline");
    const reset = data.retryAt();
    if (reset) return pausedUntil(reset, props.target.host);
    return issueError(data.failure() ?? "failed");
  };
  const showSkeleton = delayedSkeleton(() => online() && data.loading() && !detail());
  return (
    <View class="min-h-0 min-w-0 flex-1" testID="issue-panel">
      <View class="shrink-0 gap-2 border-b border-line-1 px-4 py-2">
        <If when={props.onBack}>
          <View class="flex-row items-center justify-between">
            <Button label={t("workbench.linked")} icon="arrow-left" size="small" testID="issue-back-linked" onPress={props.onBack} />
            <If when={props.onCollapse}>
              <IconButton icon="workbench" label={t("workbench.hide")} testID="issue-collapse" onPress={props.onCollapse} tip />
            </If>
          </View>
        </If>
        <View class="min-w-0 flex-row flex-wrap items-center gap-1">
          <Pressable shape="link" opensUrl label={t("pr.openOnGitHub")} onPress={() => openWeb(props.url)}
            tooltip={<Tip label={props.reference} detail={t("pr.openOnGitHub")} />}>
            <View class="min-w-0 shrink flex-row items-center gap-1">
              <Txt size="small" tone="2" lines={1} shrink>{props.reference}</Txt>
              <Icon name="external" size={14} tone="3" />
            </View>
          </Pressable>
          <View class="min-w-0 flex-1" />
          <If when={detail()}>
            {(live) => <View class="flex-row items-center gap-1" testID="issue-current-state">
              <If when={canSetState()} else={
                <>
                  <Icon name={issueStatus(live().state).icon} tone={issueStatus(live().state).tone} size={14} />
                  <Txt tone={issueStatus(live().state).tone} size="small">{issueStateName(live().state)}</Txt>
                </>
              }>
                <If when={changeState.busy()} else={
                  <Menu label={t("issue.changeState")}
                    trigger={<MenuTrigger variant="control" icon={issueStatus(live().state).icon} iconTone={issueStatus(live().state).tone} label={issueStateName(live().state)} testID="issue-state-menu" />}>
                    <Each of={otherStates()} key={(option) => option.name}>
                      {(option) => <MenuItem icon={issueStatus(option()).icon}
                        label={issueStateName(option())} onSelect={() => void changeState(option())} />}
                    </Each>
                  </Menu>
                }>
                  <Button variant="outline" disabled label={issueStateName(live().state)} icon={issueStatus(live().state).icon} testID="issue-state-menu" />
                </If>
              </If>
            </View>}
          </If>
          {props.slots?.actions?.(state)}
          <RefreshButton label={t("issue.refresh")} testID={props.onBack ? "issue-refresh" : "forge-issue-refresh"}
            offline={!online()} refreshing={online() && refreshing()} staleSince={data.staleSince()} onPress={refresh} />
          <Menu label={t("issue.options")} align="end"
            trigger={<MenuIconTrigger icon="more" label={t("issue.options")} testID="issue-panel-options" />}>
            <MenuItem label={t("issue.copyLink")} icon="copy" onSelect={() => copyText(props.url, "link")} />
            {props.slots?.menu?.(state)}
          </Menu>
        </View>
        <ReviewEdit label={t("review.editTitle")} testID="issue-title-input" value={detail()?.title ?? props.title ?? props.reference}
          allowed={writes.allowed() && writes.timeline()?.value?.canEdit === true} save={(title) => writes.update({ title: title.trim() })}>
          <Txt size="heading" weight="semibold" lines={1} grow shrink testID="issue-title">{detail()?.title ?? props.title ?? props.reference}</Txt>
        </ReviewEdit>
        <If when={[detail()?.author, ageOf(detail()?.updatedAt ?? props.updatedAt)].filter(Boolean).join(" · ")}>
          {(meta) => <Txt tone="3" size="small">{meta()}</Txt>}
        </If>
      </View>
      <If when={detail()} else={
        <View class="px-4 py-2">
          <If when={data.failure() || !online()} else={<If when={showSkeleton()}><ReadSkeleton testID="issue-loading" /></If>}>
            <ReadFailure message={unavailable()} canRetry={online() && !refreshing()} retry={refresh} testID="issue-unavailable" />
          </If>
        </View>
      }>
        {(live) => <IssueBody detail={live()} writes={writes} refreshing={refreshing()} loadOlder={props.loadOlder} onPullRequest={props.onPullRequest} />}
      </If>
      <If when={props.target && writes.allowed() && writes.timeline()?.value?.canComment ? props.target : undefined}>
        {(target) => <IssueComposer scope={reviewEntryKey({ kind: "issues", target: target(), url: props.url })} writes={writes} />}
      </If>
      {props.slots?.composer?.(state)}
    </View>
  );
}
