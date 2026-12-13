import { computed, lifecycle, openUrl, resource, Scroll, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { Swap } from "../../ui/motion";
import { openWebLink } from "../thread/open";
import { persisted } from "../../lib/persisted";
import { reportAsync } from "../../shared/feedback";
import { task, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { draftOf, requestDraftFocus, setDraft } from "../../shared/drafts";
import { openWorkbench } from "../../shared/panes";
import { canManageLinks, canWriteSourceControl, environmentOf, isOnline, LOCAL, settingsIn } from "../../store/session";
import { loadPullRequestPanel, markPullRequestReady, mergePullRequest, preferredMergeMethod, watchPullRequest } from "../../store/threads";
import type { PullRequestActionOutcome, PullRequestCheckStatus, PullRequestMergeMethod, PullRequestPanelTab, PullRequestPanelView, PullRequestView, StackPinView, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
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
import { pullRequestFocus, pullRequestKey, pullRequestReasons, pullRequestStatus, sectionOf, selectSection } from "./pullRequestStatus";

export { checksStateLabel, openPullRequestAt, pullRequestFocus, pullRequestStatus } from "./pullRequestStatus";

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

type Target = { thread: ThreadView; pr: PullRequestView };
type MergeTarget = { version: string; method: PullRequestMergeMethod; head: string; pin?: StackPinView };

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
    ? JSON.stringify([props.thread.envId, props.thread.threadId, props.pr.url, props.pr.state, props.pr.isDraft, props.pr.watching, props.pr.checksState, props.pr.reviewDecision, props.pr.syncedAt, tab(), cursor()])
    : null);
  const data = resource(source, async (key) => ({ key, result: await loadPullRequestPanel(props.thread, props.pr, tab(), cursor()) }));
  const current = () => {
    const value = data();
    return !data.error() && value && value.key === source() ? value.result : undefined;
  };
  return Object.assign(current, { loading: data.loading, refetch: data.refetch });
}

type WriteState = Exclude<PullRequestActionOutcome, "completed"> | "busy";
const writes = signal(new Map<string, WriteState>());
const outcomeLabel: Record<WriteState, () => string> = {
  busy: () => t("pr.loading"),
  queued: () => t("pr.queued"),
  verify: () => t("pr.verifyOutcome"),
  changed: () => t("pr.targetChanged"),
  failed: () => t("pr.actionFailed"),
};

function setWriteState(key: string, outcome: PullRequestActionOutcome) {
  writes.update((saved) => {
    const next = new Map(saved);
    if (outcome === "completed") next.delete(key);
    else next.set(key, outcome);
    return next;
  });
}

function usePullRequestAction(props: Target, refresh: () => void) {
  const key = () => pullRequestKey(props.thread, props.pr);
  const state = computed(() => writes().get(key()));
  const writable = () => canWriteSourceControl(props.thread);
  const blocked = () => state() === "busy" || state() === "verify" || state() === "queued";
  const run = task(async (action: MergeTarget | { version: string }) => {
    if (!writable() || blocked()) return;
    const id = key();
    writes.update((saved) => new Map(saved).set(id, "busy"));
    try {
      const result = "method" in action
        ? await mergePullRequest(props.thread, props.pr, action.method, action.head, action.version, action.pin)
        : await markPullRequestReady(props.thread, props.pr, action.version);
      setWriteState(id, result);
    } catch {
      setWriteState(id, "verify");
    } finally {
      if (key() === id) refresh();
    }
  });
  function verified(panel: PullRequestPanelView) {
    const pending = state();
    if (!pending || pending === "busy") return;
    if (panel.state === "open" && pending === "queued" && panel.inMergeQueue !== false) return;
    setWriteState(key(), "completed");
  }
  return { state, blocked, writable, run, verified };
}

function ReadyButton(props: { version: string; enabled: boolean; run: (action: { version: string }) => void }) {
  const confirmation = signal<string | null>(null);
  const armed = () => props.enabled && confirmation() === props.version;
  watch(computed(() => props.enabled ? props.version : null), () => confirmation.set(null));
  function ready() {
    if (!props.enabled) return;
    if (!armed()) return confirmation.set(props.version);
    confirmation.set(null);
    props.run({ version: props.version });
  }
  return <Button label={armed() ? t("pr.confirmReady") : t("pr.markReady")} variant="solid" testID="pr-mark-ready"
    disabled={!props.enabled} onPress={ready} />;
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
  const target = computed(() => props.enabled
    ? JSON.stringify([props.panel.version, props.panel.headSha, props.pin, selection()]) : null);
  watch(target, () => confirm.set(null));
  const armed = () => props.enabled && confirm()?.version === props.panel.version && confirm()?.head === props.panel.headSha
    && confirm()?.method === selection() && JSON.stringify(confirm()?.pin) === JSON.stringify(props.pin);
  const label = () => {
    if (armed()) return t("pr.confirmMerge");
    return props.pin ? t("pr.mergeStack") : t("pr.merge");
  };
  const merge = () => {
    const head = props.panel.headSha;
    const chosen = selection();
    const version = props.panel.version;
    if (!head || !chosen || !version || !props.enabled || props.busy) return;
    if (armed()) {
      confirm.set(null);
      props.onMerge({ version, method: chosen, head, pin: props.pin });
    } else {
      confirm.set({ version, method: chosen, head, pin: props.pin });
    }
  };
  return (
    <View class="min-w-0 flex-row flex-wrap items-center gap-1">
      <If when={armed() ? confirm() : null}>
        {(value) => <Txt size="small" tone="2" lines={2} shrink testID="pr-merge-target">
          {t("pr.confirmTarget", { method: mergeLabel[value().method](), sha: value().head.slice(0, 8), base: value().pin?.base ?? props.panel.baseBranch })}
        </Txt>}
      </If>
      <Button variant="solid" label={label()}
        testID="pr-merge" busy={props.busy} disabled={!props.enabled || props.busy || !selection()} onPress={merge} />
      <Menu label={t("pr.mergeMethod")} align="end" placement="top" width="narrow"
        trigger={<MenuIconTrigger icon="chevron-down" size={26} iconSize={12} testID="pr-merge-method" />}>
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

function requirementLabel(required: boolean | null | undefined) {
  if (required == null) return null;
  return required ? t("pr.requiredCheck") : t("pr.optionalCheck");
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
    checks: () => <>
      <If when={props.panel.checksComplete !== true}><Txt tone="warning" size="small">{t("pr.checksIncomplete")}</Txt></If>
      <If when={props.panel.checksComplete && !props.panel.checks.length}><PanelEmpty text={t("pr.noChecks")} /></If>
      <Each of={props.panel.checks} key={(check) => check.runId ?? JSON.stringify([check.name, check.url])}>
        {(check) => (
          <View class="min-w-0 flex-row items-center gap-2 border-b border-line-1 py-2">
            <View class="min-w-0 flex-1 gap-0.5">
              <Txt weight="medium">{check().name}</Txt>
              <Swap value={check().status} kind="fade" class="self-start">
                <Txt size="small" tone={check().status === "failure" ? "destructive" : "3"}>
                  {[check().placeholder ? t("pr.placeholderCheck") : checkLabel[check().status](),
                    requirementLabel(check().required)].filter(Boolean).join(" · ")}
                </Txt>
              </Swap>
              <If when={check().description}>{(description) => <Txt size="small" tone="3">{description()}</Txt>}</If>
            </View>
            <If when={check().url}>{(url) => <IconButton icon="external" label={t("pr.openOnGitHub")} onPress={() => openWeb(url())} />}</If>
          </View>
        )}
      </Each>
    </>,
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
  const key = () => pullRequestKey(props.thread, props.pr);
  const tab = computed(() => sectionOf(key()));
  const pages = signal<(string | null)[]>([null]);
  watch(tab, () => pages.set([null]));
  const cursor = () => pages().at(-1) ?? null;
  const data = loadPanel(props, tab, cursor);
  const stackData = usePullRequestStack(props);
  const stack = () => isOnline(props.thread.envId) && !stackData.error() ? stackData()?.stack : undefined;
  const loaded = () => data()?.panel;
  const refreshing = () => data.loading() || stackData.loading();
  function refresh() {
    data.refetch();
    stackData.refetch();
  }
  const action = usePullRequestAction(props, refresh);
  const verifying = signal(false);
  function verify() {
    verifying.set(true);
    refresh();
  }
  watch(() => !refreshing() ? loaded() : undefined, (panel) => {
    if (panel && (verifying() || panel.state !== "open")) action.verified(panel);
    if (!refreshing()) verifying.set(false);
  });
  const rebasing = signal(false);
  const mergePin = () => stackPin(stack(), props.pr.number, "merge");
  const enabled = () => !refreshing() && !rebasing() && action.writable() && !action.blocked();
  const validStack = () => !stackData.error() && stackData() != null && !stackData()?.error && stack()?.fresh !== false
    && (stack()?.kind !== "native" || mergePin()?.heads.at(-1)?.headSha === loaded()?.headSha);
  const timer = pending();
  watch(() => tab() === "checks" && lifecycle() !== "background" && isOnline(props.thread.envId), (visible) => {
    if (!visible) return;
    timer.every(15_000, () => { if (!data.loading()) data.refetch(); });
    return timer.cancel;
  });
  function selectTab(next: PullRequestPanelTab) {
    if (next === tab()) return;
    selectSection(key(), next);
  }
  function nextPage() {
    const next = loaded()?.nextCursor;
    if (next && !data.loading()) pages.update((current) => [...current, next]);
  }
  function footer(panel: PullRequestPanelView) {
    const state = action.state();
    if (state) return outcomeLabel[state]();
    if (panel.focus !== "ready") return pullRequestReasons(panel);
    if (!action.writable()) return t("pr.readOnly");
    if (stackData.loading()) return t("pr.loading");
    return validStack() ? prState(panel) : t("pr.stackStale");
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
            disabled={refreshing() || !isOnline(props.thread.envId) || action.state() === "busy"} onPress={verify} />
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
          writable={enabled() && loaded()?.state === "open" && !!loaded()?.version && !loaded()?.inMergeQueue}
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
          <IconButton icon="chevron-left" size={24} iconSize={14} label={t("pr.previousPage")} tip testID="pr-previous-page"
            disabled={pages().length < 2 || data.loading()} onPress={() => pages.update((current) => current.slice(0, -1))} />
          <IconButton icon="chevron-right" size={24} iconSize={14} label={t("pr.nextPage")} tip testID="pr-next-page"
            disabled={!loaded()?.nextCursor || data.loading()} onPress={nextPage} />
        </View>
      </If>
      <If when={loaded()}>
        {(panel) => (
          <View class="min-h-9 flex-row flex-wrap items-center justify-between gap-2 border-t border-line-1 px-4 py-2">
            <Txt tone={action.state() ? "warning" : pullRequestFocus(panel()).tone} size="small" shrink testID="pr-action-status">
              {footer(panel())}
            </Txt>
            <If when={panel().focus === "draft" && panel().canMarkReady && action.writable() ? panel().version : undefined}>
              {(version) => <ReadyButton version={version()} enabled={enabled()} run={(value) => void action.run(value)} />}
            </If>
            <If when={panel().focus === "ready" && validStack() && action.writable() && !action.blocked()}>
              <MergeButton thread={props.thread} panel={panel()} pin={mergePin()} enabled={enabled()} busy={action.run.busy()}
                onMerge={(target) => void action.run(target)} />
            </If>
            <If when={panel().focus === "conflicts" || panel().focus === "failing"}>
              <Button label={panel().focus === "conflicts" ? t("pr.resolveConflicts") : t("pr.fixChecks")} testID="pr-fix"
                disabled={props.thread.archived || refreshing()} onPress={() => addToComposer(props.thread,
                  panel().focus === "conflicts" ? t("pr.resolvePrompt", { url: props.pr.url }) : t("pr.fixPrompt", { url: props.pr.url }))} />
            </If>
          </View>
        )}
      </If>
    </View>
  );
}
