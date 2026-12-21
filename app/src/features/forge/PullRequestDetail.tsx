import { computed, keymap, lifecycle, openUrl, resource, Scroll, signal, View, type JSX, type ScrollRef, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { snapshotResource } from "../../lib/snapshot";
import { recentPullRequest } from "../../store/forge";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { copyFeedback, copyText } from "../../shared/feedback";
import { DiffCounts } from "../../shared/DiffCounts";
import { useReviewStack } from "./ReviewStack";
import { failingCheck } from "./handoff";
import { failureMessage } from "./failures";
import { isOnline, settingsIn } from "../../store/session";
import type { ForgeTargetView, PullRequestPanelLoad, PullRequestPanelTab, PullRequestPanelView, PullRequestView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Kbd } from "../../ui/Kbd";
import { PageTabs } from "../../ui/PageTabs";
import { PanelBar } from "../../ui/PanelBar";
import { RefreshButton } from "../../ui/RefreshButton";
import { SkeletonBar, SkeletonIcon } from "../../ui/Skeleton";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { Markdown } from "../../ui/Markdown";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { Txt } from "../../ui/Txt";
import { openWebLink } from "../thread/open";
import { pullRequestPaneFocus, sectionOf, selectSection } from "../workbench/pullRequestStatus";
import { GuideMenuItem, GuideTab } from "./guide/Guide";
import { useGuideWriter } from "./guide/writer";
import type { GuideJump } from "./guide/position";
import { PullRequestCode } from "./PullRequestCode";
import { prState, pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { ageOf, checksSummary, PullRequestRows } from "./PullRequestContent";
import { ReviewEdit } from "./ReviewFields";
import { ReviewHandoff, usePullRequestReview, type PullRequestReview } from "./PullRequestReview";
import { ReviewSection } from "./ReviewSection";
import { ReviewTimeline } from "./ReviewTimeline";
import { reviewEntryKey } from "./targets";
import { scrollbarTheme } from "../../ui/scrollbar";

export type PullRequestReader = (section: PullRequestPanelTab, cursor?: string, cacheKey?: string) => Promise<PullRequestPanelLoad>;
export type PullRequestDetailTab = "summary" | "guide" | "timeline" | "code";

export type PullRequestDetailState = {
  panel: () => PullRequestPanelView | undefined;
  refreshing: () => boolean;
  refresh: (verify?: boolean) => void;
  online?: () => boolean;
  readFailed?: () => unknown;
  headChanged: () => boolean;
  expectedHeadSha: () => string | null;
  rejectHead: () => void;
};

export type PullRequestDetailSlots = {
  primary?: (state: PullRequestDetailState) => JSX.Element;
  status?: () => string | undefined;
  statusTone?: () => "destructive" | "warning" | undefined;
  hasOutcome?: () => boolean;
  afterPrimary?: (state: PullRequestDetailState) => JSX.Element;
  actions?: (state: PullRequestDetailState) => JSX.Element;
  linkMenu?: (state: PullRequestDetailState) => JSX.Element;
  writeMenu?: (state: PullRequestDetailState) => JSX.Element;
  closingMenu?: (state: PullRequestDetailState) => JSX.Element;
  refresh?: () => void;
  handoff?: (message: string) => void;
  onMenuClose?: () => void;
  hasStack?: () => boolean;
  stack?: (state: PullRequestDetailState) => JSX.Element;
  blockMerge?: () => boolean;
  stackMerge?: () => boolean;
};

export type DetailProps = {
  target: ForgeTargetView;
  onMaximize?: () => void;
  url: string;
  title?: string;
  author?: string;
  updatedAt?: string;
  additions?: number;
  deletions?: number;
  labels?: string[];
  scopeKey: string;
  readKey: () => string;
  read: PullRequestReader;
  slots: PullRequestDetailSlots;
  useActions?: (state: PullRequestDetailState) => PullRequestDetailSlots;
  allowWrite: boolean;
  handoff?: ((message: string) => void) | undefined;
  onChanged?: () => void;
  stackMerge?: boolean;
  watchedHead?: string | null;
  onOpenLayer?: (url: string, title: string, context: ForgeTargetView) => void;
  snapshot?: Pick<PullRequestView, "state" | "isDraft" | "focus" | "checksState">;
};

const tabLabel: Record<PullRequestDetailTab, () => string> = {
  summary: () => t("pr.summary"),
  guide: () => t("pr.guide"),
  timeline: () => t("pr.timeline"),
  code: () => t("pr.code"),
};

const detailTabs: PullRequestDetailTab[] = ["summary", "guide", "timeline", "code"];
const detailTab: Record<PullRequestPanelTab | "guide", PullRequestDetailTab> = {
  guide: "guide",
  description: "summary",
  changes: "code",
  commits: "timeline",
  checks: "summary",
  reviews: "timeline",
};
const sections: Record<PullRequestDetailTab, PullRequestPanelTab | "guide"> = {
  guide: "guide",
  summary: "description",
  timeline: "commits",
  code: "changes",
};

class PanelError extends Error {
  readonly failure: PullRequestPanelLoad;
  constructor(failure: PullRequestPanelLoad) { super("Pull request unavailable"); this.failure = failure; }
}

export const hidesPanel = (failure: PullRequestPanelLoad) => failure.reason === "forbidden" || failure.reason === "unauthenticated"
  || failure.reason === "notFound" || failure.error === "insufficientScope" || failure.error === "notFound";

export function usePullRequestRead(source: () => string | null, load: (key: string) => Promise<PullRequestPanelLoad>, scope?: () => string) {
  const data = snapshotResource(source, recentPullRequest, async (key) => {
    const result = await load(key);
    if (!result.panel) throw new PanelError(result);
    return result;
  }, { scope });
  const failure = () => {
    const error = data.error();
    return error instanceof PanelError ? error.failure : undefined;
  };
  const retained = computed<{ identity: string; result: PullRequestPanelLoad; at: number } | undefined>((held) => {
    const result = data();
    const identity = scope?.() ?? source();
    if (result?.panel && identity) return held?.result === result && held.identity === identity ? held : { identity, result, at: Date.now() };
    return held?.identity === identity ? held : undefined;
  });
  const current = () => {
    const rejected = failure();
    const saved = retained();
    if (rejected && hidesPanel(rejected)) return undefined;
    return data() ?? saved?.result;
  };
  return Object.assign(current, { loading: data.loading, refetch: data.refetch, failure, error: data.error,
    staleSince: () => data.error() ? retained()?.at : undefined });

}

function PullRequestSkeleton(props: { timeline?: boolean }) {
  return <View class="gap-1" testID="pr-loading">
    <Each of={[36, 52, 45, 61, 38]} key={(width) => width}>
      {(width) => <View class="h-7 flex-row items-center gap-1.5">
        <If when={props.timeline}><SkeletonIcon /></If>
        <View class="h-2" style={{ width: `${width()}%` }}><SkeletonBar class="h-2 w-full" /></View>
      </View>}
    </Each>
  </View>;
}

function ReadFailure(props: { message: string; canRetry: boolean; retry: () => void }) {
  return <View class="min-h-7 flex-row items-center gap-2">
    <Txt tone="3" size="small" shrink>{props.message}</Txt>
    <If when={props.canRetry}><Button size="small" variant="outline" label={t("forge.retry")} onPress={props.retry} /></If>
  </View>;
}

const patchCache = new Map<string, string>();

function PullRequestPatch(props: {
  envId: string; read: PullRequestReader; cacheKey: string | null; online: boolean; head?: string; review: PullRequestReview; canResolve?: boolean; jump?: GuideJump;
}) {
  const source = computed(() => props.online ? props.cacheKey : null);
  const data = resource(source, async (scope, info) => {
    const cached = patchCache.get(scope);
    if (cached !== undefined && !info.refetching) return { patch: cached, scope };
    const head = props.head;
    const chunks: string[] = [];
    const cursors = new Set<string>();
    let cursor: string | undefined;
    do {
      const key = JSON.stringify([scope, "changes", cursor]);
      const saved = info.refetching ? undefined : recentPullRequest(key);
      const result = saved && saved.value.panel?.headSha === head
        ? saved.value : await props.read("changes", cursor, key);
      const panel = result.panel;
      if (!panel) throw new Error("Pull request diff unavailable");
      if (panel.headSha !== head) throw new Error("Pull request head changed while loading the diff");
      chunks.push(panel.patch ?? "");
      cursor = panel.nextCursor ?? undefined;
      if (cursor && cursors.has(cursor)) throw new Error("Repeated pull request diff cursor");
      if (cursor) cursors.add(cursor);
    } while (cursor && !info.signal.aborted);
    const patch = chunks.join("");
    if (!info.signal.aborted) {
      patchCache.delete(scope);
      patchCache.set(scope, patch);
      if (patchCache.size > 12) {
        const oldest = patchCache.keys().next().value;
        if (oldest !== undefined) patchCache.delete(oldest);
      }
    }
    return { patch, scope };
  });
  const patch = () => {
    const value = data();
    if (value && value.scope === props.cacheKey) return value;
    const key = props.cacheKey;
    const cached = key ? patchCache.get(key) : undefined;
    return cached === undefined ? undefined : { patch: cached };
  };
  return (
    <If when={patch()} else={
      <View class="px-3 py-2">
        <If when={data.error() || !props.online} else={<PullRequestSkeleton />}>
          <ReadFailure message={props.online ? t("pr.loadFailed") : t("pr.offline")} canRetry={props.online} retry={() => data.refetch()} />
        </If>
      </View>
    }>
      {(value) => <PullRequestCode envId={props.envId} patch={value().patch} review={props.review} head={props.head} canResolve={props.canResolve} jump={props.jump} />}
    </If>
  );
}

export function PullRequestDetail(props: DetailProps) {
  const guides = () => settingsIn(props.target.envId).reviewGuidesEnabled;
  const tabs = computed(() => detailTabs.filter((choice) => choice !== "guide" || guides()));
  const tab = computed(() => {
    const requested = detailTab[sectionOf(props.scopeKey)];
    return requested === "guide" && !guides() ? "summary" : requested;
  });
  const jump = signal<GuideJump | undefined>(undefined);
  const openCode = (location: GuideJump) => {
    jump.set(location);
    selectSection(props.scopeKey, "changes");
  };
  const online = () => isOnline(props.target.envId);
  const generation = signal(0);
  watch(online, (connected) => { if (!connected) generation.update((value) => value + 1); });
  const key = computed(() => {
    if (!online()) return null;
    return generation() ? JSON.stringify([props.readKey(), generation()]) : props.readKey();
  });
  const identity = computed(() => JSON.stringify([props.scopeKey, props.target.projectId]));
  const data = usePullRequestRead(key, (id) => props.read("description", undefined, id), identity);
  const panel = () => data()?.panel ?? undefined;
  const activityRevision = signal(0);
  const readKey = computed(() => key() ? JSON.stringify([key(), activityRevision(), panel()?.headSha]) : null);
  const writer = useGuideWriter(props, readKey, () => tab() === "guide");
  const pinned = signal<string | null>(null);
  const codeKey = computed(() => pinned() ? JSON.stringify([identity(), pinned(), panel()?.baseBranch]) : null);
  const activityKey = computed(() => online() ? JSON.stringify([identity(), generation()]) : null);
  const rejected = signal(false);
  const loadHead = signal(false);
  const watchedChange = signal<string | null>(null);
  let previousWatch = props.watchedHead;
  watch(() => props.watchedHead, (head) => {
    if (head && previousWatch && previousWatch !== head && pinned()) watchedChange.set(head);
    previousWatch = head;
  });
  const headChanged = () => rejected() || Boolean(pinned() && ((panel()?.headSha && panel()?.headSha !== pinned())
    || (watchedChange() && watchedChange() !== pinned())));
  const stack = useReviewStack(props, key, panel);
  let refetchActivity: (() => void) | undefined;
  let activityLoading: (() => boolean) | undefined;
  const verifyWrite = signal(false);
  const refreshAfter = signal(false);
  const refresh = (verify = false) => {
    if (!online()) return;
    if (verify) verifyWrite.set(true);
    if (data.loading()) { refreshAfter.set(true); return; }
    data.refetch();
    stack.refresh();
    activityRevision.update((value) => value + 1);
    refetchActivity?.();
  };
  watch(computed(() => !data.loading() ? panel()?.headSha : undefined), (head) => {
    if (!head || (pinned() && !loadHead())) return;
    if (loadHead() && (rejected() || watchedChange()) && pinned() === head) {
      loadHead.set(false);
      return;
    }
    pinned.set(head);
    watchedChange.set(null);
    rejected.set(false);
    loadHead.set(false);
  });
  const timer = pending();
  watch(() => lifecycle() !== "background" && online() && panel()?.state === "open"
    && (panel()?.checksState === "pending" || panel()?.checks?.some((check) => check.status === "pending")
      || panel()?.focus === "incomplete" || (panel()?.focus === "verifyMerge" && panel()?.mergeability === "unknown")), (visible) => {
    if (!visible) return;
    timer.every(15_000, () => { if (!data.loading() && !activityLoading?.()) refresh(); });
    return timer.cancel;
  });
  const detailState = { panel, refreshing: data.loading, online, readFailed: data.error, headChanged, expectedHeadSha: pinned, refresh,
    rejectHead: () => { rejected.set(true); refresh(); } };
  const actions = props.useActions?.(detailState);
  const recentPost = signal<{ body: string; previous: ReadonlySet<string> } | null>(null);
  const review = usePullRequestReview({
    target: () => props.target, detail: detailState,
    scope: () => reviewEntryKey({ kind: "pullRequests", target: props.target, url: props.url }),
    activityKey, url: () => props.url,
    allow: () => props.allowWrite, get handoff() { return props.handoff ?? actions?.handoff; },
    onChanged: () => props.onChanged?.(), useStackMerge: () => stack.blockMerge() || actions?.blockMerge?.() === true,
    onCommentPosted: (body, previous) => {
      recentPost.set({ body, previous });
      selectSection(props.scopeKey, "commits");
    },
  });
  refetchActivity = review.activity.refetch;
  activityLoading = review.activity.loading;
  const modern = review.hasReviewData;
  const legacy = () => Boolean(actions && (!modern() || actions.stackMerge?.() || actions.hasOutcome?.()));
  watch(() => [data.loading(), review.activity.loading()] as const, ([loading, activityLoading]) => {
    if (loading) return;
    if (refreshAfter()) {
      refreshAfter.set(false);
      refresh();
      return;
    }
    if (verifyWrite() && !activityLoading) {
      verifyWrite.set(false);
      if (!data.error() && !review.activity.error()) review.refreshed();
    }
  });
  const unavailable = () => {
    const failure = data.failure();
    if (!online()) return t("pr.offline");
    return failure ? failureMessage(failure, props.target) : t("pr.loadFailed");
  };
  const state = () => panel() ?? props.snapshot;
  const checkDurations = computed(() => {
    const events = review.activityValue()?.checkEvents.filter((event) => !event.headSha || event.headSha === panel()?.headSha) ?? [];
    const starts = new Map(events.filter((event) => event.status === "pending").map((event) => [event.id, Date.parse(event.at)]));
    const durations = new Map<string, number>();
    for (const event of events) {
      const start = starts.get(event.id);
      const end = Date.parse(event.at);
      if (event.status !== "pending" && start !== undefined && end >= start) {
        durations.set(event.id, end - start);
        durations.set(event.name, end - start);
      }
    }
    return durations;
  });
  const number = () => t("pr.number", { number: props.target.number });
  const title = () => review.field("title") ?? props.title ?? props.target.repository;
  const descriptionOpen = signal(true);
  const checksOverride = signal<boolean | null>(null);
  const failing = () => panel()?.checks.some(failingCheck) === true;
  const checksOpen = () => checksOverride() ?? (failing() || sectionOf(props.scopeKey) === "checks");
  const stackOpen = signal(true);
  const checkScroll = pending();
  const skeletonTimer = pending();
  const showSkeleton = signal(false);
  watch(() => Boolean(online() && (data.loading() || review.activity.loading())), (loading) => {
    showSkeleton.set(false);
    if (loading) skeletonTimer.after(150, () => showSkeleton.set(true));
    return skeletonTimer.cancel;
  });
  let section: ViewRef | undefined;
  let scroller: ScrollRef | undefined;
  let scrollY = 0;
  const postedId = () => {
    const post = recentPost();
    const viewer = panel()?.permissions?.viewer?.toLowerCase();
    if (!post) return;
    return review.activityValue()?.comments.find(({ id, author, body }) =>
      !post.previous.has(id) && body === post.body && (!viewer || author?.toLowerCase() === viewer))?.id;
  };
  const scrollTo = (row: ViewRef, onVisible?: () => void) => {
    void Promise.all([scroller?.measure(), row.measure()]).then(([scroll, target]) => {
      if (!scroll || !target) return;
      scroller?.scrollTo({ y: scrollY + target.pagePosition.y - scroll.pagePosition.y, animated: false });
      onVisible?.();
    });
  };

  const choose = (value: PullRequestDetailTab) => { jump.set(undefined); selectSection(props.scopeKey, sections[value]); };
  const revealChecks = () => {
    choose("summary");
    checksOverride.set(true);
    checkScroll.frame(() => { if (section) scrollTo(section); });
  };
  const loadNewHead = () => {
    jump.set(undefined);
    const latest = panel()?.headSha;
    if (latest && latest !== pinned()) {
      pinned.set(latest);
      watchedChange.set(null);
      rejected.set(false);
    } else loadHead.set(true);
    refresh(true);
  };
  const focus = () => {
    const value = panel();
    if (!value) return props.snapshot ? pullRequestPaneFocus(props.snapshot) : undefined;
    if (value.state === "open" && value.inMergeQueue) return pullRequestPaneFocus({ ...value, focus: "queued" });
    if (value.state === "open" && value.isDraft) return pullRequestPaneFocus({ ...value, focus: "draft" });
    if (value.canMerge && (value.focus === "noChecks" || value.focus === "noReview")) {
      return { ...pullRequestPaneFocus({ ...value, focus: "ready" }), label: t("pr.readyToMerge") };
    }
    if (value.state === "open" && !value.canMerge && value.permissions?.autoMergeEnabled) {
      return { label: t("review.autoOn"), icon: "history", tone: "3", tab: "checks" } as const;
    }
    if (!value.canMerge && (value.focus === "noChecks" || value.focus === "noReview" || value.focus === "unverifiedChecks")) {
      if (!value.mergeMethods.length) return pullRequestPaneFocus({ ...value, focus: "noMethod" });
      if (!value.mergeability || value.mergeability === "unknown") {
        return { label: t("pr.checkingMerge"), icon: "pending", tone: "3", tab: "description" } as const;
      }
      return pullRequestPaneFocus({ ...value, focus: "verifyMerge" });
    }
    return pullRequestPaneFocus(value);
  };
  const advisory = () => {
    const value = panel();
    if (!value?.canMerge) return undefined;
    if (value.focus === "noChecks") return t("pr.noChecks");
    if (value.focus === "noReview") return t("pr.notReviewed");
    return undefined;
  };
  const openSection = (next: PullRequestPanelTab) => next === "checks" ? revealChecks() : choose(detailTab[next]);
  const reasons = () => panel()?.reasons.slice(1) ?? [];
  const status = () => headChanged() ? t("pr.newCommits", { sha: pinned()?.slice(0, 8) ?? "" }) : (legacy() ? actions?.status?.() : undefined) ?? review.status();
  const statusTone = () => {
    if (headChanged()) return "warning";
    return (legacy() ? actions?.statusTone?.() : undefined) ?? review.statusTone();
  };
  const crumb = () => {
    const value = state();
    return value ? { icon: pullRequestIcon(value), tone: pullRequestTone(value), label: prState(value) } : undefined;
  };
  keymap.bind("mod+shift+c", () => copyText(props.url));
  keymap.bind("mod+shift+k", () => copyText(number()));
  return (
    <View class="@container min-h-0 min-w-0 flex-1" testID="pr-panel">
      <PanelBar>
        <View class="min-w-0 flex-1 flex-row items-center pl-1">
          <Pressable shape="link" opensUrl label={t("pr.openOnGitHub")} testID="pr-open-web"
            tooltip={<Tip label={t("pr.openOnGitHub")} detail={props.target.repository} />} onPress={() => void openUrl(props.url)}>
            <View class="min-w-0 shrink flex-row items-center gap-1.5">
              <Icon name={crumb()?.icon ?? "pull-request"} tone={crumb()?.tone ?? "3"} size={16} />
              <Txt size="small" tone="3" lines={1} shrink>{props.target.repository}</Txt>
              <Txt size="small" weight="medium" tabular>{number()}</Txt>
              <Txt size="small" tone="3">{crumb()?.label}</Txt>
            </View>
          </Pressable>
        </View>
        {props.slots.actions?.(detailState)}
        {props.slots.afterPrimary?.(detailState)}
        <View onTouchStart={(event) => event.stopPropagation()}>
          <RefreshButton label={t("pr.refresh")} testID="pr-refresh" offline={!online()}
            refreshing={online() && (data.loading() || review.activity.loading())} staleSince={data.staleSince() ?? review.activityStaleSince()}
            onPress={() => { verifyWrite.set(true); if (actions?.refresh) actions.refresh(); else refresh(true); }} />
        </View>
        <Menu label={t("pr.options")} align="end"
          onOpenChange={(open) => { if (!open) { actions?.onMenuClose?.(); review.menuClosed(); } }}
          trigger={<MenuIconTrigger icon="more" label={t("pr.options")} iconSize={14} size={24} testID="pr-panel-options" />}>
          <MenuItem label={t("pr.openOnGitHub")} onSelect={() => void openUrl(props.url)} />
          <MenuItem label={t("pr.copyLink")} testID="pr-copy-link" trailing={<Kbd keys="mod+shift+c" />} onSelect={() => copyText(props.url)} />
          <MenuItem label={t("forge.copyPrNumber")} testID="pr-copy-number" trailing={<Kbd keys="mod+shift+k" />} onSelect={() => copyText(number())} />
          <MenuItem label={t("forge.copyCheckout")} testID="pr-copy-checkout" onSelect={() => copyText(`gh pr checkout ${props.target.number}`)} />
          <MenuSeparator />
          <ReviewHandoff canRepair={review.canRepair()} onRepair={() => review.repair("findings")} handoff={review.handoff} />
          <GuideMenuItem writer={writer} />
          {actions?.closingMenu?.(detailState)}
          {props.slots.writeMenu?.(detailState)}
          {review.writeMenu()}
          {props.slots.linkMenu?.(detailState)}
          {actions?.linkMenu?.(detailState)}
          {props.slots.closingMenu?.(detailState)}
          {review.closingMenu()}
        </Menu>
      </PanelBar>
      <View class="min-h-[76px] shrink-0 gap-0.5 px-3 pt-1">
        <ReviewEdit label={t("review.editTitle")} value={title()} testID="pr-title-input" scope={review.scope()} hoverEdit
          allowed={review.writable() && panel()?.permissions?.canEdit === true} save={(value) => review.update({ title: value.trim() })}>
          <Txt size="level" weight="semibold" lines={1} grow shrink testID="pr-title">{title()}</Txt>
        </ReviewEdit>
        <View class="h-5 min-w-0 flex-row items-center gap-2">
          <Txt size="small" tone="2" lines={1} shrink>{panel()?.author ?? props.author}</Txt>
          <Txt size="small" tone="3">{ageOf(panel()?.updatedAt ?? props.updatedAt)}</Txt>
          <If when={typeof panel()?.changedFiles === "number"}>
            <Txt size="small" tone="3">{tn("thread.filesChanged", panel()?.changedFiles ?? 0)}</Txt>
          </If>
          <If when={typeof (panel()?.additions ?? props.additions) === "number" && typeof (panel()?.deletions ?? props.deletions) === "number"}>
            <DiffCounts added={panel()?.additions ?? props.additions ?? 0} removed={panel()?.deletions ?? props.deletions ?? 0} />
          </If>
        </View>
        <View class="h-5 min-w-0 flex-row items-center gap-1.5">
          <If when={panel()} else={<If when={showSkeleton()}><SkeletonBar class="h-2 w-40" /></If>}>
            {(value) => <View class="min-w-0 flex-row items-center gap-1.5" testID="pr-branches">
              <CopyDetail text={value().headBranch} label={t("forge.copyHead")} />
              <Icon name="arrow-right" size={14} tone="3" />
              <CopyDetail text={value().baseBranch} label={t("pr.copyBase")} />
            </View>}
          </If>
        </View>
      </View>
      <View class="h-10 shrink-0 flex-row items-center gap-2 border-y border-line-1 px-3" testID={headChanged() ? "pr-new-commits" : "pr-status-row"}>
        <View class="min-w-0 flex-1 flex-row items-center gap-1.5" testID="pr-action-status">
          <If when={status()} else={
            <If when={focus()} else={<If when={showSkeleton()}><SkeletonBar class="h-2 w-28" /></If>}>
              {(current) => <Pressable shape="link" label={current().label} onPress={() => openSection(current().tab)} testID="pr-open-checks">
                <View class="min-w-0 shrink flex-row items-center gap-1.5">
                  <Icon name={current().icon} size={16} tone={current().tone} />
                  <Txt size="small" lines={1} shrink tone={current().tone} testID="pr-status-summary">{current().label}</Txt>
                  <If when={advisory()}>{(text) => <Txt size="kbd" tone="3" lines={1} shrink>{text()}</Txt>}</If>
                </View>
              </Pressable>}
            </If>
          }>
            <Icon name={statusTone() ? "alert-circle" : "merged"} size={16} tone={statusTone() ?? "3"} />
            <Txt size="small" lines={2} shrink tone={statusTone() ?? "2"}
              testID={statusTone() ? "pr-write-feedback" : "pr-merge-target"}>{status()}</Txt>
          </If>
          <If when={!status() && reasons().length}>
            <Menu label={t("pr.moreReasons")} align="start"
              trigger={<MenuTrigger variant="control" label={t("pr.reasonCount", { count: reasons().length })} />}>
              <Each of={panel()?.reasons ?? []} key={(reason) => reason}>
                {(reason) => {
                  const value = () => pullRequestPaneFocus({ focus: reason(), checksState: panel()?.checksState });
                  return <MenuItem label={value().label} onSelect={() => openSection(value().tab)} />;
                }}
              </Each>
            </Menu>
          </If>
        </View>
        <If when={headChanged()} else={
          <If when={legacy() && !review.overridesAction()} else={review.primary()}>{actions?.primary?.(detailState)}</If>
        }>
          <Button label={t("pr.loadNewCommits")} size="small" variant="outline" disabled={!online() || data.loading()} busy={data.loading()} onPress={loadNewHead} />
        </If>
      </View>
      <View class="shrink-0 flex-row border-b border-line-1 px-3">
        <PageTabs<PullRequestDetailTab> variant="text" label={t("nav.review")} value={tab()} onChange={choose}
          counts={{ timeline: panel()?.commentCount ?? undefined, code: panel()?.changedFiles ?? undefined }}
          options={tabs().map((choice) => ({ value: choice, label: tabLabel[choice](), testID: `pr-tab-${choice}` }))} />
      </View>
      <If when={tab() === "guide"}>
        <GuideTab writer={writer} url={props.url} target={props.target} onOpen={openCode} onAsk={review.handoff} />
      </If>
      <If when={tab() === "code"} else={
        <If when={tab() !== "guide"}><Scroll scrollbar={scrollbarTheme} smoothWheel ref={(view) => { scroller = view; }} onScroll={({ offset }) => { scrollY = offset.y; }}
          class="min-h-0 flex-1" contentClass="gap-2 px-3 py-2">
          <If when={tab() === "summary"} else={
            <If when={review.activityValue()} else={
              <If when={review.activity.error() || !online()} else={<If when={showSkeleton()}><PullRequestSkeleton timeline /></If>}>
                <ReadFailure message={online() ? t("pr.loadFailed") : t("pr.offline")} canRetry={online()} retry={() => review.activity.refetch()} />
              </If>
            }>
              <ReviewTimeline review={review} canResolve={panel()?.permissions?.canResolve}
                postedId={postedId()} revealPosted={(row) => scrollTo(row, () => recentPost.set(null))} />
            </If>
          }>
            {review.metadata()}
            <If when={!modern() && props.labels?.length}>
              <View class="flex-row flex-wrap gap-2">
                <Txt size="small" weight="medium">{t("issue.labels")}</Txt>
                <Txt size="small" tone="2" shrink>{props.labels?.join(", ")}</Txt>
              </View>
            </If>
            <If when={panel()} else={
              <If when={data.error() || !online()} else={<If when={showSkeleton()}><PullRequestSkeleton /></If>}>
                <ReadFailure message={unavailable()} canRetry={online()} retry={() => refresh()} />
              </If>
            }>
              {(value) => <ReviewEdit label={t("pr.description")} value={review.field("body") ?? ""} testID="pr-description-input" scope={review.scope()} multiline
                section={{ open: descriptionOpen(), toggle: () => descriptionOpen.update((value) => !value) }}
                allowed={review.writable() && value().permissions?.canEdit === true} save={(body) => review.update({ body })}>
                <If when={review.field("body")} else={<Txt tone="3" size="small">{t("pr.noDescription")}</Txt>}>
                  {(body) => <Markdown size="small" text={body()} onLinkPress={openWebLink} testID="pr-description" />}
                </If>
              </ReviewEdit>}
            </If>
            <If when={stack.visible() || actions?.hasStack?.() || props.slots.stack}>
              <ReviewSection label={t("pr.stack")} open={stackOpen()} toggle={() => stackOpen.update((open) => !open)}>
                {stack.render()}
                {props.slots.stack?.(detailState)}
                {actions?.stack?.(detailState)}
              </ReviewSection>
            </If>
            <If when={panel()}>
              {(value) => <ReviewSection label={t("pr.checks")} note={checksSummary(value().checks)} open={checksOpen()} toggle={() => checksOverride.set(!checksOpen())}
                sectionRef={(view) => { section = view; }} testID="pr-checks-section">
                <PullRequestRows panel={value()} section="checks" hoverTail checkDurations={checkDurations()} onFixCheck={review.canRepair() ? (check) => review.repair({ check }) : undefined} />
              </ReviewSection>}
            </If>
          </If>

        </Scroll></If>
      }>
        <PullRequestPatch jump={jump()} envId={props.target.envId} read={props.read} cacheKey={codeKey()} online={online()} head={pinned() ?? undefined} review={review} canResolve={panel()?.permissions?.canResolve} />
      </If>
      {review.composer()}
    </View>
  );
}

function CopyDetail(props: { text: string; label: string }) {
  const feedback = copyFeedback();
  return <Pressable shape="link" label={props.label} tooltip={<Tip label={props.label} detail={props.text} />}
    onPress={() => feedback.copy(props.text)}>
    <View class="min-w-0 shrink flex-row items-center gap-1">
      <Txt size="code" tone="2" shrink>{props.text}</Txt>
      <Icon name={feedback.copied() ? "check" : "copy"} size={14} tone="3" />
    </View>
  </Pressable>;
}
