import { computed, openUrl, resource, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { CopyIconButton } from "../../shared/CopyButton";
import { openWorkbench } from "../../shared/panes";
import { openWebLink } from "../thread/open";
import { task, watch } from "../../lib/reactive";
import { canWriteSourceControl, isOnline } from "../../store/session";
import { loadIssue, loadIssueComments, setIssueState } from "../../store/threads";
import type { IssueCommentsLoad, IssueDetailView, IssueFailure, IssueLoad, IssueStateView, ThreadIssueView, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { prState, pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { openForgePage } from "../shell/navigation";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Markdown } from "../../ui/Markdown";
import { Menu, MenuIconTrigger, MenuItem } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { errorStatus, StatusLine } from "../../ui/Status";
import { showToast } from "../../ui/Toast";
import { issueError, showIssues } from "../thread/Issues";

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

export function IssueBody(props: { detail: IssueDetailView; loadOlder: CommentsLoader; refreshing: boolean }) {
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
      <If when={props.detail.assignees.length}>
        <View class="gap-1">
          <Txt weight="medium" size="small">{t("issue.assignees")}</Txt>
          <Txt tone="2" size="small">{props.detail.assignees.join(", ")}</Txt>
        </View>
      </If>
      <If when={props.detail.labels.length}>
        <View class="gap-1">
          <Txt weight="medium" size="small">{t("issue.labels")}</Txt>
          <Txt tone="2" size="small">{props.detail.labels.join(", ")}</Txt>
        </View>
      </If>
      <If when={props.detail.linkedPullRequests.length}>
        <View class="gap-1 border-t border-line-1 pt-3">
          <Txt weight="medium" size="small">{t("issue.linkedPullRequests")}</Txt>
          <Each of={props.detail.linkedPullRequests} key={(pr) => pr.url}>
            {(pr) => <Pressable shape="row" label={pr().title} onPress={() => openWebLink(pr().url)}>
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
      <If when={props.detail.comments.length || props.detail.commentsTruncated}>
        <View class="gap-2 border-t border-line-1 pt-3">
          <Txt weight="medium" size="small">{t("issue.comments")}</Txt>
          <If when={cursor()}>
            <Button label={t("issue.loadOlder")} busy={load.busy()} disabled={props.refreshing || load.busy()}
              testID="issue-load-older" onPress={() => void load()} />
          </If>
          <If when={error()}>{(reason) => <StatusLine status={errorStatus(issueError(reason()))} multiline />}</If>
          <If when={props.detail.commentsTruncated && !props.detail.commentsCursor}>
            <Txt tone="3" size="small">{t("issue.commentsTruncated")}</Txt>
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
      </If>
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

export function useIssueDetail(props: { thread: ThreadView; issue: ThreadIssueView }) {
  const query = computed(() => isOnline(props.thread.envId) ? JSON.stringify([props.thread.envId, props.thread.threadId, props.issue.url]) : null);
  return useIssueRead(query, () => loadIssue(props.thread, props.issue));
}

export function IssueRefreshFailure(props: { reason: IssueFailure }) {
  return <View class="px-4 py-2"><StatusLine status={errorStatus(issueError(props.reason),
    { testID: "issue-refresh-failed" })} multiline /></View>;
}

export function IssuePanel(props: { thread: ThreadView; issue: ThreadIssueView }) {
  const online = () => isOnline(props.thread.envId);
  const data = useIssueDetail(props);
  const detail = data.detail;
  const failed = (reason: IssueFailure) => showToast(() => issueError(reason), { tone: "error", key: "issue-state" });
  const changeState = task(async (state: IssueStateView) => {
    if (!canWriteSourceControl(props.thread) || !detail()?.canSetState || state.name === detail()?.state.name) return;
    try {
      const result = await setIssueState(props.thread, props.issue, state.name);
      if (result.error) failed(result.error);
    } catch {
      failed("failed");
    } finally {
      data.refetch();
    }
  });
  const unavailable = () => {
    const reason = data.failure();
    if (!online()) return t("issue.offline");
    if (reason) return issueError(reason);
    return t("issue.loading");
  };
  return (
    <View class="min-h-0 min-w-0 flex-1" testID="issue-panel">
      <View class="gap-2 border-b border-line-1 px-4 pb-3 pt-3">
        <View class="min-w-0 flex-row items-center gap-1">
          <Icon name="info" size={16} tone="3" />
          <Txt grow shrink size="small" lines={1} tone="3">{props.issue.key.scope} {props.issue.displayKey}</Txt>
          <IconButton icon="external" label={t("pr.openOnGitHub")} tip onPress={() => openWeb(props.issue.url)} />
          <CopyIconButton label={t("issue.copyLink")} text={() => props.issue.url} />
          <IconButton icon="refresh" label={t("issue.refresh")} testID="issue-refresh" tip disabled={!online() || data.loading()}
            onPress={() => data.refetch()} />
          <Menu label={t("issue.options")} align="end"
            trigger={<MenuIconTrigger icon="more" label={t("issue.options")} testID="issue-panel-options" />}>
            <MenuItem label={t("workbench.linked")} icon="pull-request" onSelect={() => openWorkbench("linked")} />
            <MenuItem label={t("forge.viewAllIssues")} icon="arrow-right" testID="issue-view-all" onSelect={() => openForgePage("issues")} />
            <MenuItem label={t("issue.manage")} icon="info" testID="issue-panel-manage" onSelect={() => showIssues(props.thread)} />
          </Menu>
        </View>
        <Txt weight="medium" testID="issue-title">{detail()?.title ?? props.issue.title}</Txt>
        <If when={detail()}>
          {(live) => (
            <View class="min-w-0 flex-row items-center gap-2">
              <Txt tone={live().state.category === "open" ? "success" : "3"} size="small" testID="issue-current-state">
                {issueStateName(live().state)}
              </Txt>
              <If when={live().canSetState && !data.failure() && canWriteSourceControl(props.thread)}>
                <Menu label={t("issue.changeState")} width="narrow"
                  trigger={<MenuIconTrigger icon="chevron-down" size={24} iconSize={12} testID="issue-state-menu" />}>
                  <Each of={live().states} key={(state) => state.name}>
                    {(state) => <MenuItem label={issueStateName(state())} checkable checked={state().name === live().state.name}
                      disabled={changeState.busy() || data.loading()} onSelect={() => void changeState(state())} />}
                  </Each>
                </Menu>
              </If>
              <Txt grow shrink lines={1} size="small" tone="3">{live().author}</Txt>
            </View>
          )}
        </If>
      </View>
      <If when={detail() && data.failure()}>{(reason) => <IssueRefreshFailure reason={reason()} />}</If>
      <If when={detail()} else={<View class="px-4 py-3"><Txt tone="3" size="small">{unavailable()}</Txt></View>}>
        {(live) => <IssueBody detail={live()} refreshing={data.loading() || changeState.busy()}
          loadOlder={(cursor) => loadIssueComments(props.thread, props.issue, cursor)} />}
      </If>
    </View>
  );
}
