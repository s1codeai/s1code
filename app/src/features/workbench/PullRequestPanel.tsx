import { computed, lifecycle, openUrl, resource, Scroll, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { Swap } from "../../ui/motion";
import { openWebLink } from "../thread/open";
import { persisted } from "../../lib/persisted";
import { reportAsync } from "../../shared/feedback";
import { task, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { draftOf, requestDraftFocus, setDraft } from "../../shared/drafts";
import { openPullRequest, openWorkbench } from "../../shared/panes";
import { canManageLinks, canWriteSourceControl, environmentOf, isOnline, LOCAL, settingsIn } from "../../store/session";
import { loadPullRequestPanel, loadPullRequestStack, markPullRequestReady, mergePullRequest, preferredMergeMethod, watchPullRequest } from "../../store/threads";
import type { PullRequestChecksState, PullRequestCheckStatus, PullRequestMergeMethod, PullRequestPanelTab, PullRequestPanelView, PullRequestReviewDecision, PullRequestView, StackPinView, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Chip } from "../../ui/Chip";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Markdown } from "../../ui/Markdown";
import { Menu, MenuIconTrigger, MenuItem } from "../../ui/Menu";
import { PatchView } from "../../ui/PatchView";
import { Txt } from "../../ui/Txt";
import { prState, pullRequestIcon, pullRequestTone, showPullRequests } from "../thread/PullRequests";
import { openForgePage } from "../shell/navigation";
import { PullRequestStack, stackPin, usePullRequestStack } from "./PullRequestStack";
import { CopyIconButton } from "../../shared/CopyButton";
import { DetailRow, MetaRow } from "./DetailsParts";

export const pullRequestPanelTabs: PullRequestPanelTab[] = ["description", "changes", "commits", "checks", "reviews"];
export const pullRequestPanelTabLabel: Record<PullRequestPanelTab, () => string> = {
  description: () => t("pr.description"),
  changes: () => t("pr.changes"),
  commits: () => t("pr.commits"),
  checks: () => t("pr.checks"),
  reviews: () => t("pr.reviews"),
};
const mergeLabel: Record<PullRequestMergeMethod, () => string> = {
  merge: () => t("pr.mergeCommit"),
  squash: () => t("pr.squash"),
  rebase: () => t("pr.rebase"),
  fastForward: () => t("pr.fastForward"),
};
const checkLabel: Record<PullRequestCheckStatus, () => string> = {
  pending: () => t("pr.pending"),
  actionRequired: () => t("pr.actionRequired"),
  success: () => t("pr.passing"),
  failure: () => t("pr.failing"),
  skipped: () => t("pr.skipped"),
  neutral: () => t("pr.neutral"),
  cancelled: () => t("pr.cancelled"),
};
export const checksStateLabel: Record<PullRequestChecksState, () => string> = {
  passing: () => t("pr.passing"),
  failing: () => t("pr.failing"),
  pending: () => t("pr.pending"),
};

type Target = { thread: ThreadView; pr: PullRequestView };
type RowAction = "resolve" | "ready" | "fix" | "merge";
type MergeTarget = { method: PullRequestMergeMethod; head: string; pin?: StackPinView };

const lastSelectedMethod = persisted<PullRequestMergeMethod>("pull-request-merge-method", "merge", {
  parse: (value) => {
    if (value === "merge" || value === "squash" || value === "rebase" || value === "fastForward") return value;
    return undefined;
  },
  format: (value) => value,
});

function openWeb(url: string) {
  if (/^https?:\/\//i.test(url)) void openUrl(url);
}

function addToComposer(thread: ThreadView, message: string) {
  const current = draftOf(thread).trimEnd();
  setDraft(thread, current ? `${current}\n\n${message}` : message);
  requestDraftFocus(thread);
}

function canMerge(panel: PullRequestPanelView) {
  return panel.state === "open" && !panel.isDraft && panel.headSha != null
    && panel.mergeability === "mergeable" && panel.checksState !== "failing"
    && panel.mergeMethods.length > 0;
}

const reviewDecisionLabels: Record<PullRequestReviewDecision, () => string> = {
  approved: () => t("pr.approved"),
  changesRequested: () => t("pr.changesRequested"),
  reviewRequired: () => t("pr.reviewRequired"),
};

export function pullRequestStatus(pr: Pick<PullRequestView, "checksState" | "reviewDecision">) {
  return [
    pr.checksState ? t("forge.checkSummary", { state: checksStateLabel[pr.checksState]() }) : t("pr.noChecks"),
    pr.reviewDecision ? reviewDecisionLabels[pr.reviewDecision]() : t("pr.noReviewDecision"),
  ].join(" · ");
}

export function WatchButton(props: Target & { closed: boolean }) {
  const available = () => environmentOf(props.thread.envId)?.watchPullRequests === true
    && (props.pr.watching || (!props.closed && props.thread.canWatchPullRequests));
  const enabled = () => available() && canManageLinks(props.thread);
  const toggle = task(async () => {
    if (enabled()) await reportAsync(watchPullRequest(props.thread, props.pr, !props.pr.watching));
  });
  return (
    <If when={available()}>
      <IconButton icon="bell" label={props.pr.watching ? t("pr.stopWatch") : t("pr.watch")}
        selected={props.pr.watching} badge={props.pr.watching} disabled={!enabled() || toggle.busy()}
        testID={`pr-${props.pr.watching ? "unwatch" : "watch"}-${props.pr.repository}-${props.pr.number}`}
        onPress={() => void toggle()} />
    </If>
  );
}

export function loadPanel(props: Target, tab: () => PullRequestPanelTab, cursor: () => string | null) {
  const source = computed(() => isOnline(props.thread.envId)
    ? JSON.stringify([props.thread.envId, props.thread.threadId, props.pr.url, props.pr.state, props.pr.isDraft, props.pr.watching, props.pr.checksState, props.pr.reviewDecision, tab(), cursor()])
    : null);
  return resource(source, () => loadPullRequestPanel(props.thread, props.pr, tab(), cursor()));
}

function usePullRequestAction(props: Target, refresh: () => void) {
  const error = signal(false);
  const writable = () => canWriteSourceControl(props.thread);
  const run = task(async (action: "ready" | MergeTarget) => {
    if (!writable()) return;
    error.set(false);
    try {
      const result = action === "ready"
        ? await markPullRequestReady(props.thread, props.pr)
        : await mergePullRequest(props.thread, props.pr, action.method, action.head, action.pin);
      error.set(!result.ok);
    } catch {
      error.set(true);
    } finally {
      refresh();
    }
  });
  return { error, writable, run };
}

function MergeButton(props: {
  thread: ThreadView;
  panel: PullRequestPanelView;
  busy: boolean;
  enabled: boolean;
  pin?: StackPinView;
  onMerge: (target: MergeTarget) => void;
}) {
  const method = signal<PullRequestMergeMethod | null>(null);
  const confirm = signal<MergeTarget | null>(null);
  const methods = () => props.pin ? props.panel.mergeMethods.filter((value) => value !== "fastForward") : props.panel.mergeMethods;
  const selection = () => preferredMergeMethod(props.thread, methods(), method(), lastSelectedMethod());
  const armed = () => confirm()?.head === props.panel.headSha && confirm()?.method === selection()
    && JSON.stringify(confirm()?.pin) === JSON.stringify(props.pin);
  const label = () => {
    if (armed()) return t("pr.confirmMerge");
    return props.pin ? t("pr.mergeStack") : t("pr.merge");
  };
  const merge = () => {
    const head = props.panel.headSha;
    const chosen = selection();
    if (!head || !chosen || !props.enabled || props.busy) return;
    if (armed()) {
      confirm.set(null);
      props.onMerge({ method: chosen, head, pin: props.pin });
    } else {
      confirm.set({ method: chosen, head, pin: props.pin });
    }
  };
  return (
    <View class="flex-row items-center gap-1">
      <Button variant="solid" label={label()}
        testID="pr-merge" busy={props.busy} disabled={!props.enabled || props.busy || !selection()} onPress={merge} />
      <Menu label={t("pr.mergeMethod")} align="end" placement="top" width="narrow"
        trigger={<MenuIconTrigger icon="chevron-down" size={26} testID="pr-merge-method" />}>
        <Each of={methods()}>
          {(entry) => (
            <MenuItem label={mergeLabel[entry()]()} checked={selection() === entry()} checkable
              onSelect={() => { method.set(entry()); lastSelectedMethod.set(entry()); confirm.set(null); }} />
          )}
        </Each>
      </Menu>
    </View>
  );
}

function PanelEmpty(props: { text: string }) {
  return <Txt tone="3" size="small">{props.text}</Txt>;
}

function Changes(props: { patch: string; envId: string }) {
  return (
    <If when={props.patch.startsWith("diff --git ")} else={
      <Scroll class="min-h-0 flex-1" contentClass="px-4 py-3">
        <Txt size="code">{props.patch}</Txt>
      </Scroll>
    }>
      <PatchView patch={props.patch} layout="unified" colorScheme={settingsIn(props.envId).diff.colorScheme} softWrap={false} testID="pr-changes" />
    </If>
  );
}

export function PullRequestPanelContent(props: { panel: PullRequestPanelView; tab: PullRequestPanelTab; envId?: string; fitContent?: boolean }) {
  const content: Record<PullRequestPanelTab, () => JSX.Element> = {
    description: () => <If when={props.panel.body} else={<PanelEmpty text={t("pr.noDescription")} />}>
      {(body) => <Markdown text={body()} onLinkPress={openWebLink} testID="pr-description" />}
    </If>,
    changes: () => <PanelEmpty text={t("pr.noChanges")} />,
    commits: () => <If when={props.panel.commits.length} else={<PanelEmpty text={t("diff.scope.noCommits")} />}>
      <Each of={props.panel.commits} key={(commit) => commit.sha}>
        {(commit) => (
          <View class="min-w-0 gap-0.5 border-b border-line-1 py-2">
            <Txt weight="medium">{commit().title}</Txt>
            <Txt tone="3" size="small">{[commit().sha.slice(0, 7), commit().author].filter(Boolean).join(" · ")}</Txt>
          </View>
        )}
      </Each>
    </If>,
    checks: () => <If when={props.panel.checks.length} else={<PanelEmpty text={t("pr.noChecks")} />}>
      <Each of={props.panel.checks} key={(check) => check.name}>
        {(check) => (
          <View class="min-w-0 flex-row items-center gap-2 border-b border-line-1 py-2">
            <View class="min-w-0 flex-1 gap-0.5">
              <Txt weight="medium">{check().name}</Txt>
              <Swap value={check().status} kind="fade" class="self-start">
                <Txt size="small" tone={check().status === "failure" ? "destructive" : "3"}>{checkLabel[check().status]()}</Txt>
              </Swap>
              <If when={check().description}>{(description) => <Txt size="small" tone="3">{description()}</Txt>}</If>
            </View>
            <If when={check().url}>{(url) => <IconButton icon="external" label={t("pr.openOnGitHub")} onPress={() => openWeb(url())} />}</If>
          </View>
        )}
      </Each>
    </If>,
    reviews: () => <If when={props.panel.reviews.length} else={<PanelEmpty text={t("pr.noReviews")} />}>
      <Each of={props.panel.reviews} key={(review) => review.id}>
        {(review) => (
          <View class="min-w-0 gap-1.5 border-b border-line-1 py-2">
            <View class="min-w-0 flex-row flex-wrap items-center gap-2">
              <Txt size="small" weight="medium">{review().author ?? t("pr.unknownAuthor")}</Txt>
              <If when={review().path}>
                {(path) => <Txt tone="3" size="small">{review().line ? `${path()}:${review().line}` : path()}</Txt>}
              </If>
              <If when={review().state}>
                {(state) => <Txt tone="3" size="small">{reviewStatus(state())}</Txt>}
              </If>
            </View>
            <If when={review().body}>{(body) => <Markdown text={body()} size="small" onLinkPress={openWebLink} />}</If>
          </View>
        )}
      </Each>
    </If>,
  };
  return (
    <If when={props.tab === "changes" ? props.panel.patch : null} else={
      <Scroll class="min-h-0" classList={{ "flex-1": !props.fitContent, shrink: props.fitContent === true }}
        contentClass="gap-2 px-4 py-3">{content[props.tab]()}</Scroll>
    }>
      {(patch) => <Changes patch={patch()} envId={props.envId ?? LOCAL} />}
    </If>
  );
}

const reviewLabels: Partial<Record<string, () => string>> = {
  APPROVED: () => t("pr.approved"),
  CHANGES_REQUESTED: () => t("pr.changesRequested"),
  DISMISSED: () => t("pr.dismissed"),
  PENDING: () => t("pr.pending"),
  COMMENTED: () => t("pr.commented"),
};

function reviewStatus(state: string) {
  return reviewLabels[state]?.() ?? state;
}

export function PullRequestPanel(props: Target) {
  const tab = signal<PullRequestPanelTab>("description");
  const pages = signal<(string | null)[]>([null]);
  const cursor = () => pages().at(-1) ?? null;
  const data = loadPanel(props, tab, cursor);
  const stackData = usePullRequestStack(props);
  const stack = () => stackData()?.stack;
  const loaded = () => data()?.panel;
  const refreshing = () => data.loading() || stackData.loading();
  function refresh() {
    data.refetch();
    stackData.refetch();
  }
  const action = usePullRequestAction(props, refresh);
  const rebasing = signal(false);
  const mergePin = () => stackPin(stack(), props.pr.number, "merge");
  const canSubmitMerge = () => !refreshing() && stackData() != null && !stackData()?.error && stack()?.fresh !== false
    && (stack()?.kind !== "native" || mergePin()?.heads.at(-1)?.headSha === loaded()?.headSha);
  const timer = pending();
  watch(() => tab() === "checks" && lifecycle() !== "background" && isOnline(props.thread.envId), (visible) => {
    if (!visible) return;
    timer.every(15_000, () => { if (!data.loading()) data.refetch(); });
    return timer.cancel;
  });
  function selectTab(next: PullRequestPanelTab) {
    if (next === tab()) return;
    pages.set([null]);
    tab.set(next);
  }
  function nextPage() {
    const next = loaded()?.nextCursor;
    if (next && !data.loading()) pages.update((current) => [...current, next]);
  }
  function unavailableText() {
    if (!isOnline(props.thread.envId)) return t("pr.offline");
    return data.loading() ? t("pr.loading") : t("pr.loadFailed");
  }
  return (
    <View class="min-h-0 min-w-0 flex-1" testID="pr-panel">
      <View class="gap-2 border-b border-line-1 px-4 pb-3 pt-3">
        <View class="min-w-0 flex-row items-center gap-1">
          <Icon name={pullRequestIcon(loaded() ?? props.pr)} size={16} tone={pullRequestTone(loaded() ?? props.pr)} />
          <Txt grow shrink size="small" lines={1} tone="3">
            {loaded() ? t("pr.branches", { head: loaded()?.headBranch ?? "", base: loaded()?.baseBranch ?? "" }) : props.pr.repository}
          </Txt>
          <If when={props.thread.pullRequests.some((link) => link.url === props.pr.url)}>
            <WatchButton thread={props.thread} pr={props.pr} closed={(loaded()?.state ?? props.pr.state) !== "open"} />
          </If>
          <IconButton icon="external" label={t("pr.openOnGitHub")} testID="pr-open-web" tip onPress={() => openWeb(props.pr.url)} />
          <CopyIconButton label={t("pr.copyLink")} testID="pr-copy-link" text={() => props.pr.url} />
          <IconButton icon="refresh" label={t("pr.refresh")} testID="pr-refresh" tip
            disabled={refreshing() || !isOnline(props.thread.envId)} onPress={refresh} />
          <Menu label={t("pr.options")} align="end"
            trigger={<MenuIconTrigger icon="more" label={t("pr.options")} testID="pr-panel-options" />}>
            <MenuItem label={t("pr.addToChat")} icon="chat" testID="pr-add-to-chat" disabled={props.thread.archived}
              onSelect={() => addToComposer(props.thread, props.pr.url)} />
            <MenuItem label={t("workbench.linked")} icon="pull-request" onSelect={() => openWorkbench("linked")} />
            <MenuItem label={t("forge.viewAllPullRequests")} icon="arrow-right" testID="pr-view-all"
              onSelect={() => openForgePage("pullRequests")} />
            <MenuItem label={t("pr.manage")} testID="pr-panel-manage" icon="pull-request"
              onSelect={() => showPullRequests(props.thread)} />
          </Menu>
        </View>
        <View class="min-w-0 flex-row items-start gap-2">
          <Txt grow shrink weight="medium" lines={2}>{loaded()?.title ?? props.pr.title ?? props.pr.repository}</Txt>
          <Txt tone="3">{t("pr.number", { number: props.pr.number })}</Txt>
        </View>
        <If when={loaded()}>
          {(panel) => <Txt size="small" tone="3" lines={1} testID="pr-status-summary">{pullRequestStatus(panel())}</Txt>}
        </If>
      </View>
      <Scroll horizontal scrollbar={false} class="shrink-0 border-b border-line-1" contentClass="flex-row gap-0.5 px-2 py-1">
        <Each of={pullRequestPanelTabs}>
          {(entry) => <Button label={pullRequestPanelTabLabel[entry()]()} selected={tab() === entry()} onPress={() => selectTab(entry())}
            testID={`pr-tab-${entry()}`} />}
        </Each>
      </Scroll>
      <If when={stack()}>
        {(value) => <PullRequestStack thread={props.thread} pr={props.pr} stack={value()}
          writable={action.writable() && !refreshing() && !action.run.busy()}
          refresh={refresh} onBusy={(busy) => rebasing.set(busy)} />}
      </If>
      <If when={loaded()} else={
        <View class="min-h-0 flex-1 px-4 py-3">
          <PanelEmpty text={unavailableText()} />
        </View>
      }>
        {(panel) => <PullRequestPanelContent panel={panel()} tab={tab()} envId={props.thread.envId} />}
      </If>
      <If when={pages().length > 1 || loaded()?.nextCursor}>
        <View class="flex-row items-center justify-end gap-0.5 border-t border-line-1 px-2 py-1">
          <IconButton icon="chevron-left" iconSize={14} label={t("pr.previousPage")} tip testID="pr-previous-page"
            disabled={pages().length < 2 || data.loading()} onPress={() => pages.update((current) => current.slice(0, -1))} />
          <IconButton icon="chevron-right" iconSize={14} label={t("pr.nextPage")} tip testID="pr-next-page"
            disabled={!loaded()?.nextCursor || data.loading()} onPress={nextPage} />
        </View>
      </If>
      <If when={loaded()}>
        {(panel) => (
          <View class="min-h-9 flex-row flex-wrap items-center justify-between gap-2 border-t border-line-1 px-4 py-2">
            <Txt tone={action.error() ? "destructive" : "3"} size="small">
              {action.error() ? t("pr.actionFailed") : prState(panel())}
            </Txt>
            <If when={panel().canMarkReady}>
              <Button label={t("pr.markReady")} variant="solid" testID="pr-mark-ready"
                busy={action.run.busy()} disabled={!action.writable() || action.run.busy() || rebasing()}
                onPress={() => void action.run("ready")} />
            </If>
            <If when={canMerge(panel()) && (stack()?.kind !== "native" || mergePin())}>
              <MergeButton thread={props.thread} panel={panel()} pin={mergePin()} enabled={action.writable() && canSubmitMerge() && !rebasing()} busy={action.run.busy()}
                onMerge={(target) => void action.run(target)} />
            </If>
          </View>
        )}
      </If>
    </View>
  );
}

export function PullRequestDetailsRow(props: Target) {
  const data = loadPanel(props, () => "description", () => null);
  const action = usePullRequestAction(props, () => data.refetch());
  const panel = () => data()?.panel;
  const confirmed = signal<MergeTarget | null>(null);
  const mergeTarget = () => {
    const current = panel();
    const method = current && preferredMergeMethod(props.thread, current.mergeMethods, null, lastSelectedMethod());
    return method && current?.headSha ? { head: current.headSha, method } : null;
  };
  const armed = () => confirmed()?.head === mergeTarget()?.head && confirmed()?.method === mergeTarget()?.method && confirmed() !== null;
  const chip = (): RowAction | null => {
    const current = panel();
    if (!current || !action.writable() || current.state !== "open") return null;
    if (current.mergeability === "conflicting") return "resolve";
    if (current.isDraft) return current.canMarkReady ? "ready" : null;
    if (current.checksState === "failing") return "fix";
    if (current.checksState === "pending") return null;
    return canMerge(current) ? "merge" : null;
  };
  const labels: Record<RowAction, () => string> = {
    resolve: () => t("pr.resolveConflicts"),
    ready: () => t("pr.markReady"),
    fix: () => t("pr.fixChecks"),
    merge: () => armed() ? t("pr.confirmMerge") : t("pr.merge"),
  };
  const open = () => openPullRequest(props.thread, props.pr);
  const prepareMerge = task(async (target: MergeTarget) => {
    const result = await loadPullRequestStack(props.thread, props.pr);
    if (result.error || result.stack?.kind === "native" || result.stack?.fresh === false) {
      open();
    } else {
      confirmed.set(target);
    }
  });
  const urgent: Record<RowAction, boolean> = { resolve: true, ready: false, fix: true, merge: false };
  const status = () => {
    const current = panel();
    if (!current) return "";
    if (current.mergeability === "conflicting") return t("pr.conflicts");
    if (current.isDraft || !current.checksState) return prState(current);
    return t("forge.checkSummary", { state: checksStateLabel[current.checksState]() });
  };
  const working = () => action.run.busy() || prepareMerge.busy();
  function act(kind: RowAction) {
    switch (kind) {
      case "merge": {
        const target = mergeTarget();
        if (!target || action.run.busy() || prepareMerge.busy()) break;
        if (armed()) {
          confirmed.set(null);
          void action.run(target);
        } else {
          void prepareMerge(target);
        }
        break;
      }
      case "ready": void action.run("ready"); break;
      case "resolve": addToComposer(props.thread, t("pr.resolvePrompt", { url: props.pr.url })); break;
      case "fix": addToComposer(props.thread, t("pr.fixPrompt", { url: props.pr.url })); break;
    }
  }
  return (
    <View testID="details-pr-row" class="w-full">
      <DetailRow
        icon={pullRequestIcon(panel() ?? props.pr)}
        iconTone={pullRequestTone(panel() ?? props.pr)}
        label={panel()?.title ?? props.pr.title ?? props.pr.repository}
        accessibilityLabel={t("pr.openPanel")}
        testID="details-pr-open"
        detail={<Txt size="small" tone="3" tabular>{t("pr.number", { number: props.pr.number })}</Txt>}
        onPress={open}
      />
      <If when={chip()}>
        {(kind) => (
          <MetaRow text={status()} tone={urgent[kind()] ? "destructive" : "3"} testID="details-pr-status">
            <Chip label={labels[kind()]()} accessibilityLabel={labels[kind()]()} tone={urgent[kind()] ? "destructive" : "default"}
              testID="details-pr-action" busy={working()} disabled={working()} onPress={() => act(kind())} />
          </MetaRow>
        )}
      </If>
    </View>
  );
}
