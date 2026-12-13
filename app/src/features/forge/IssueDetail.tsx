import { computed, openUrl, resource, Scroll, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { copyText } from "../../shared/feedback";
import { isOnline } from "../../store/session";
import type { IssueActionResult, IssueCommentsLoad, IssueDetailView, IssueFailure, IssueLoad,
  IssuePullRequestView, IssueStateView } from "../../store/types";
import { Button } from "../../ui/Button";
import { prState, pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Markdown } from "../../ui/Markdown";
import { Menu, MenuIconTrigger, MenuItem, MenuTrigger } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { errorStatus, StatusLine } from "../../ui/Status";
import { showToast } from "../../ui/Toast";
import { issueError } from "../thread/Issues";
import { openWebLink } from "../thread/open";
import { ageOf } from "./PullRequestContent";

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

function IssueBody(props: { detail: IssueDetailView; loadOlder: CommentsLoader; refreshing: boolean; onPullRequest: (pr: IssuePullRequestView) => void }) {
  const older = signal<IssueCommentsLoad | null>(null);
  const error = signal<IssueFailure | null>(null);
  const comments = () => [...(older()?.comments ?? []), ...props.detail.comments];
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
    <Scroll class="min-h-0 flex-1" contentClass="gap-4 px-4 py-3">
      <If when={props.detail.body} else={<Txt size="small" tone="3">{t("pr.noDescription")}</Txt>}>
        {(body) => <Markdown text={body()} onLinkPress={openWebLink} testID="issue-description" />}
      </If>
      <If when={props.detail.labels.length}>
        <View class="min-w-0 flex-row flex-wrap items-center gap-1.5">
          <Txt weight="medium" size="small">{t("issue.labels")}</Txt>
          <Each of={props.detail.labels} key={(label) => label}>
            {(label) => <View class="rounded-full bg-surface-2 px-2 py-0.5"><Txt tone="2" size="small">{label()}</Txt></View>}
          </Each>
        </View>
      </If>
      <If when={props.detail.assignees.length}>
        <View class="min-w-0 flex-row flex-wrap items-center gap-1.5">
          <Txt weight="medium" size="small">{t("issue.assignees")}</Txt>
          <Txt tone="2" size="small" shrink>{props.detail.assignees.join(", ")}</Txt>
        </View>
      </If>
      <If when={props.detail.linkedPullRequests.length}>
        <View class="gap-1 border-t border-line-1 pt-3">
          <Txt weight="medium" size="small">{t("issue.linkedPullRequests")}</Txt>
          <Each of={props.detail.linkedPullRequests} key={(pr) => pr.url}>
            {(pr) => <Pressable shape="row" label={pr().title} onPress={() => props.onPullRequest(pr())}>
              <View class="min-w-0 flex-row items-center gap-2 py-1">
                <Icon name={pullRequestIcon(pr())} size={14} tone={pullRequestTone({ state: pr().state, isDraft: false })} />
                <View class="min-w-0 flex-1 gap-0.5">
                  <Txt tone="2" size="small" lines={1}>{pr().title}</Txt>
                  <Txt tone="3" size="small" lines={1}>{[prState({ state: pr().state, isDraft: false }),
                    pr().closesIssue ? t("issue.closing") : t("issue.mentioned")].join(" · ")}</Txt>
                </View>
              </View>
            </Pressable>}
          </Each>
        </View>
      </If>
      <View class="gap-2 border-t border-line-1 pt-3">
          <Txt weight="medium" size="small">{t("issue.activity")}</Txt>
          <If when={cursor()}>
            <Button label={t("issue.loadOlder")} busy={load.busy()} disabled={props.refreshing || load.busy()}
              testID="issue-load-older" onPress={() => void load()} />
          </If>
          <If when={error()}>{(reason) => <StatusLine status={errorStatus(issueError(reason()))} multiline />}</If>
          <If when={props.detail.commentsTruncated && !props.detail.commentsCursor}>
            <Txt tone="3" size="small">{t("issue.commentsTruncated")}</Txt>
          </If>
          <If when={!comments().length && !props.detail.commentsTruncated}>
            <Txt size="small" tone="3">{t("issue.noActivity")}</Txt>
          </If>
          <Each of={comments()} key={(comment) => comment.id}>
            {(comment) => (
              <View class="gap-1.5 border-b border-line-1 pb-2">
                <Txt tone="2" size="small" weight="medium">{comment().author ?? t("pr.unknownAuthor")}</Txt>
                <Markdown text={comment().body} size="small" onLinkPress={openWebLink} />
              </View>
            )}
          </Each>
      </View>
    </Scroll>
  );
}

class IssueReadError extends Error {
  readonly reason: IssueFailure;

  constructor(reason: IssueFailure) {
    super(reason);
    this.reason = reason;
  }
}

export function useIssueRead(query: () => string | null, read: () => Promise<IssueLoad>) {
  const data = resource(query, async (key) => {
    const result = await read();
    if (!result.detail) throw new IssueReadError(result.error ?? "failed");
    return { key, detail: result.detail };
  });
  const detail = () => {
    const current = data();
    return current && current.key === query() ? current.detail : undefined;
  };
  const failure = (): IssueFailure | null => {
    const error = data.error();
    if (error instanceof IssueReadError) return error.reason;
    return error ? "failed" : null;
  };
  return { detail, failure, loading: data.loading, refetch: data.refetch };
}


function IssueRefreshFailure(props: { reason: IssueFailure }) {
  return <View class="px-4 py-2"><StatusLine status={errorStatus(issueError(props.reason),
    { testID: "issue-refresh-failed" })} multiline /></View>;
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
  url: string;
  reference: string;
  title?: string;
  updatedAt?: string;
  readKey: () => string;
  read: () => Promise<IssueLoad>;
  loadOlder: CommentsLoader;
  writable?: boolean;
  setState?: (state: string) => Promise<IssueActionResult>;
  onStateChanged?: () => void;
  onBack?: () => void;
  onCollapse?: () => void;
  onPullRequest: (pr: IssuePullRequestView) => void;
  slots?: IssueDetailSlots;
}) {
  const online = () => isOnline(props.envId);
  const data = useIssueRead(computed(() => online() ? props.readKey() : null), props.read);
  const detail = data.detail;
  const failed = (reason: IssueFailure) => showToast(() => issueError(reason), { tone: "error", key: "issue-state" });
  const changeState = task(async (state: IssueStateView) => {
    if (!props.writable || !detail()?.canSetState || state.name === detail()?.state.name) return;
    try {
      const result = await props.setState?.(state.name);
      if (result?.error) failed(result.error);
      else if (result) props.onStateChanged?.();
    } catch {
      failed("failed");
    } finally {
      data.refetch();
    }
  });
  const refreshing = () => data.loading() || changeState.busy();
  const otherStates = () => detail()?.states.filter((state) => state.name !== detail()?.state.name) ?? [];
  const canSetState = () => props.setState && props.writable && detail()?.canSetState && !data.failure() && otherStates().length > 0;
  const refresh = () => data.refetch();
  const state = { detail, refreshing, refresh };
  const unavailable = () => {
    if (!online()) return t("issue.offline");
    const failure = data.failure();
    return failure ? issueError(failure) : t("issue.loading");
  };
  return (
    <View class="min-h-0 min-w-0 flex-1" testID="issue-panel">
      <View class="shrink-0 gap-2 border-b border-line-1 px-4 py-2">
        <View class="min-w-0 flex-row flex-wrap items-center gap-1">
          <If when={props.onBack}>
            <Button label={t("workbench.linked")} icon="arrow-left" size="small" testID="issue-back-linked" onPress={props.onBack} />
          </If>
          <Txt size="small" tone="3" grow shrink lines={1}>{props.reference}</Txt>
          <IconButton icon="external" label={t("pr.openOnGitHub")} tip onPress={() => openWeb(props.url)} />
          <If when={props.onCollapse}>
            <IconButton icon="workbench" label={t("workbench.hide")} testID="issue-collapse" onPress={props.onCollapse} tip />
          </If>
        </View>
        <Txt size="heading" weight="semibold" lines={3} testID="issue-title">{detail()?.title ?? props.title ?? props.reference}</Txt>
        <If when={[detail()?.author, ageOf(props.updatedAt)].filter(Boolean).join(" · ")}>
          {(meta) => <Txt tone="3" size="small">{meta()}</Txt>}
        </If>
        <View class="min-w-0 flex-row flex-wrap items-center gap-1">
          <If when={detail()}>
            {(live) => <View class="flex-row items-center gap-1" testID="issue-current-state">
              <If when={canSetState()} else={
                <Txt tone={live().state.category === "open" ? "success" : "3"} size="small">
                  {issueStateName(live().state)}
                </Txt>
              }>
                <If when={refreshing()} else={
                  <Menu label={t("issue.changeState")} width="narrow"
                    trigger={<MenuTrigger variant="control" icon="info" label={issueStateName(live().state)} testID="issue-state-menu" />}>
                    <Each of={otherStates()} key={(option) => option.name}>
                      {(option) => <MenuItem icon={option().category === "open" ? "info" : "check-circle"}
                        label={issueStateName(option())} disabled={refreshing()} onSelect={() => void changeState(option())} />}
                    </Each>
                  </Menu>
                }>
                  <Button variant="outline" disabled label={issueStateName(live().state)} icon="info" testID="issue-state-menu" />
                </If>
              </If>
            </View>}
          </If>
          {props.slots?.actions?.(state)}
          <IconButton icon="refresh" label={t("issue.refresh")} testID={props.onBack ? "issue-refresh" : "forge-issue-refresh"}
            tip disabled={!online() || refreshing()} onPress={refresh} />
          <Menu label={t("issue.options")} align="end"
            trigger={<MenuIconTrigger icon="more" label={t("issue.options")} testID="issue-panel-options" />}>
            <MenuItem label={t("issue.copyLink")} icon="copy" onSelect={() => copyText(props.url)} />
            {props.slots?.menu?.(state)}
          </Menu>
        </View>
      </View>
      <If when={detail() && data.failure()}>{(reason) => <IssueRefreshFailure reason={reason()} />}</If>
      <If when={detail()} else={
        <View class="items-start gap-2 px-4 py-3">
          <Txt tone="3" size="small">{unavailable()}</Txt>
          <If when={online() && !refreshing()}><Button label={t("forge.retry")} onPress={refresh} /></If>
        </View>
      }>
        {(live) => <IssueBody detail={live()} refreshing={refreshing()} loadOlder={props.loadOlder} onPullRequest={props.onPullRequest} />}
      </If>
      {props.slots?.composer?.(state)}
    </View>
  );
}
