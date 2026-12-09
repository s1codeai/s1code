import { computed, openUrl, resource, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { openWebLink } from "../thread/open";
import { task } from "../../lib/reactive";
import { isOnline } from "../../store/session";
import { loadIssue, setIssueState } from "../../store/threads";
import type { IssueDetailView, IssueFailure, IssueStateView, ThreadIssueView, ThreadView } from "../../store/types";
import { openForgePage } from "../shell/navigation";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Markdown } from "../../ui/Markdown";
import { Menu, MenuIconTrigger, MenuItem } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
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

export function IssueBody(props: { detail: IssueDetailView }) {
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
                <Icon name="pull-request" size={14} tone="3" />
                <Txt shrink tone="2" size="small" lines={1}>{pr().title}</Txt>
              </View>
            </Pressable>}
          </Each>
        </View>
      </If>
      <If when={props.detail.comments.length || props.detail.commentsTruncated}>
        <View class="gap-2 border-t border-line-1 pt-3">
          <Txt weight="medium" size="small">{t("issue.comments")}</Txt>
          <If when={props.detail.commentsTruncated}>
            <Txt tone="3" size="small">{t("issue.commentsTruncated")}</Txt>
          </If>
          <Each of={props.detail.comments} key={(comment) => comment.id}>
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

export function IssuePanel(props: { thread: ThreadView; issue: ThreadIssueView }) {
  const online = () => isOnline(props.thread.envId);
  const query = computed(() => online() ? JSON.stringify([props.thread.envId, props.thread.threadId, props.issue.url]) : null);
  const data = resource(query, () => loadIssue(props.thread, props.issue));
  const detail = () => data()?.detail;
  const error = signal<IssueFailure | null>(null);
  const changeState = task(async (state: IssueStateView) => {
    if (!online() || !detail()?.canSetState || props.thread.archived || state.name === detail()?.state.name) return;
    error.set(null);
    try {
      const result = await setIssueState(props.thread, props.issue, state.name);
      error.set(result.error ?? null);
    } catch {
      error.set("failed");
    } finally {
      data.refetch();
    }
  });
  const unavailable = () => {
    const reason = data()?.error;
    if (!online()) return t("pr.offline");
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
          <IconButton icon="refresh" label={t("pr.refresh")} tip disabled={!online() || data.loading()}
            onPress={() => { error.set(null); data.refetch(); }} />
          <Menu label={t("issue.options")} align="end"
            trigger={<MenuIconTrigger icon="more" label={t("issue.options")} testID="issue-panel-options" />}>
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
              <If when={live().canSetState && !props.thread.archived && online()}>
                <Menu label={t("issue.changeState")} width="narrow"
                  trigger={<MenuIconTrigger icon="chevron-down" size={24} testID="issue-state-menu" />}>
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
        <If when={error()}>{(reason) => <Txt tone="destructive" size="small">{issueError(reason())}</Txt>}</If>
      </View>
      <If when={detail()} else={<View class="px-4 py-3"><Txt tone="3" size="small">{unavailable()}</Txt></View>}>
        {(live) => <IssueBody detail={live()} />}
      </If>
    </View>
  );
}
