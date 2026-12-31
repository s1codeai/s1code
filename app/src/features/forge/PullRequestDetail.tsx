import { computed, resource, signal, untracked, View, type JSX, type ScrollRef, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { keptOpen } from "../../lib/kept";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { CopyMenu } from "../../shared/CopyMenu";
import { DiffCounts } from "../../shared/DiffCounts";
import { openFileInWorkbench } from "../../shared/panes";
import type { WorkspaceSubject } from "../../store/assets";
import { recentPullRequest } from "../../store/forge";
import { isOnline, settingsIn } from "../../store/session";
import type { ForgeTargetView, PullRequestPanelLoad, PullRequestPanelTab, PullRequestPanelView, PullRequestView, ResolvedPullRequestView, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Clamp } from "../../ui/Clamp";
import { Icon } from "../../ui/Icon";
import { Markdown } from "../../ui/Markdown";
import { Menu, MenuIconTrigger, MenuSeparator } from "../../ui/Menu";
import { Reveal } from "../../ui/motion";
import { PageTabs } from "../../ui/PageTabs";
import { PanelBar } from "../../ui/PanelBar";
import { RefreshButton } from "../../ui/RefreshButton";
import { Txt } from "../../ui/Txt";
import { DiffSkeleton } from "../workbench/DiffFiles";
import { availableCheckout } from "../workbench/git";
import { sectionOf, selectSection } from "../workbench/pullRequestStatus";
import { openWebLink } from "../thread/open";
import { failureMessage } from "./failures";
import { GuideSection } from "./guide/Guide";
import type { GuideJump } from "./guide/position";
import { useGuideWriter } from "./guide/writer";
import { bindCopyKeys, OpenOnHostItem, pullThing, thingEntries } from "./LinkItems";
import { PullRequestCard, type CardSection } from "./PullRequestCard";
import { ReviewChat, useReviewChat } from "./ReviewChat";
import { PullRequestCode } from "./PullRequestCode";
import { keepUnchanged, patchFiles, type PaneFile } from "../workbench/DiffFiles";
import { PullRequestHeader } from "./PullRequestHeader";
import { awaitsChecks, useChangeSignal, usePanelPolling, usePullRequestRead } from "./pullRequestReads";
import { ReviewHandoff, usePullRequestReview, type Ask, type PullRequestReview } from "./PullRequestReview";
import { CardSkeleton } from "./DetailCard";
import { ReadFailure, ReadSkeleton } from "./ReadStates";
import { chatRoom, DetailBar, DetailChrome, DetailScroll, foldFor, HideListItem, roomFor } from "./DetailLayout";
import { CommentBox, ReviewSubmit } from "./ReviewCompose";
import { ReviewEdit, ReviewReactions } from "./ReviewFields";
import { ReviewSection } from "./ReviewSection";
import { useReviewStack } from "./ReviewStack";
import { ReviewTimeline, usePullRequestActivityFilter } from "./ReviewTimeline";
import { reviewEntryKey } from "./targets";

export type PullRequestReader = (section: PullRequestPanelTab, cursor?: string, cacheKey?: string) => Promise<PullRequestPanelLoad>;
type DetailView = "summary" | "changes";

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

export type KnownPullRequest = () => ResolvedPullRequestView | undefined;

export type PullRequestDetailSlots = {
  primary?: (state: PullRequestDetailState) => JSX.Element;
  status?: () => string | undefined;
  statusTone?: () => "destructive" | "warning" | undefined;
  hasOutcome?: () => boolean;
  checkout?: { button: (known: KnownPullRequest) => JSX.Element; menu: (known: KnownPullRequest) => JSX.Element };
  actions?: (state: PullRequestDetailState) => JSX.Element;
  changeItems?: () => JSX.Element;
  linkItem?: () => JSX.Element;
  refresh?: () => void;
  handoff?: (message: string) => void;
  hasStack?: () => boolean;
  stack?: (state: PullRequestDetailState) => JSX.Element;
  blockMerge?: () => boolean;
  stackMerge?: () => boolean;
};

export type DetailProps = {
  target: ForgeTargetView;
  chatParent?: ThreadView;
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

const viewLabel: Record<DetailView, () => string> = { summary: () => t("pr.summary"), changes: () => t("pr.code") };
const views = Object.keys(viewLabel) as DetailView[];
const viewSection: Record<DetailView, PullRequestPanelTab> = { summary: "description", changes: "changes" };

const askElsewhere = (handoff: (message: string) => void): Ask => (message, selection) => {
  const quoted = selection?.kind === "review-comment" ? [`${selection.filePath} ${selection.rangeLabel}`, selection.diff] : [];
  handoff([...quoted, message].filter(Boolean).join("\n\n"));
};

const loadedFiles = new Map<string, PaneFile[]>();

function PullRequestPatch(props: {
  envId: string; read: PullRequestReader; cacheKey: string | null; online: boolean; head?: string; review: PullRequestReview; canResolve?: boolean;
  jump?: GuideJump; active: boolean; width: number; onOpen: (path: string) => void; subject: (path: string) => WorkspaceSubject | undefined;
}) {
  const source = computed(() => props.online ? props.cacheKey : null);
  const data = resource(source, async (scope, info) => {
    const cached = loadedFiles.get(scope);
    if (cached && !info.refetching) return { files: cached, scope };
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
    const files = keepUnchanged(patchFiles(chunks.join("")), cached);
    if (!info.signal.aborted) {
      loadedFiles.delete(scope);
      loadedFiles.set(scope, files);
      if (loadedFiles.size > 12) {
        const oldest = loadedFiles.keys().next().value;
        if (oldest !== undefined) loadedFiles.delete(oldest);
      }
    }
    return { files, scope };
  });
  const files = computed(() => {
    const value = data();
    if (value && value.scope === props.cacheKey) return value.files;
    return props.cacheKey ? loadedFiles.get(props.cacheKey) : undefined;
  });
  return (
    <If when={files()} else={
      <If when={data.error() || !props.online} else={<DiffSkeleton count={5} />}>
        <View class="px-4 py-2">
          <ReadFailure message={props.online ? t("pr.loadFailed") : t("pr.offline")} canRetry={props.online} busy={data.loading()} retry={() => data.refetch()} />
        </View>
      </If>
    }>
      {(value) => <PullRequestCode envId={props.envId} files={value()} review={props.review} head={props.head} canResolve={props.canResolve}
        jump={props.jump} active={props.active} width={props.width} bottomInset={chatRoom} onOpen={props.onOpen} subject={props.subject} />}
    </If>
  );
}

function usePullRequestState(props: DetailProps, hooks: { stack: () => void; activity: { refetch: () => void; loading: () => boolean } | undefined }) {
  const online = () => isOnline(props.target.envId);
  const key = computed(() => props.readKey());
  const identity = computed(() => JSON.stringify([props.scopeKey, props.target.projectId]));
  const data = usePullRequestRead(key, online, (id) => props.read("description", undefined, id), identity);
  const panel = () => data()?.panel ?? undefined;
  const known: KnownPullRequest = () => {
    const shown = panel();
    return shown && { number: props.target.number, url: props.url, title: shown.title, state: shown.state, headBranch: shown.headBranch, baseBranch: shown.baseBranch };
  };
  const pinned = signal<string | null>(null);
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
  const asked = signal(false);
  const again = signal(false);
  const refresh = (verify = false) => {
    if (!online()) return;
    if (verify) {
      asked.set(true);
      hooks.stack();
      hooks.activity?.refetch();
    }
    if (data.loading()) again.set(true);
    else data.refetch();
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
  watch(data.loading, (loading) => {
    if (loading || !again()) return;
    again.set(false);
    data.refetch();
  });
  usePanelPolling({ enabled: () => online() && panel()?.state === "open", waiting: () => awaitsChecks(panel()), loading: data.loading, read: () => refresh() });
  useChangeSignal(panel, identity, () => {
    if (!hooks.activity?.loading()) hooks.activity?.refetch();
    props.onChanged?.();
  });
  const loadNewHead = () => {
    const latest = panel()?.headSha;
    if (latest && latest !== pinned()) {
      pinned.set(latest);
      watchedChange.set(null);
      rejected.set(false);
    } else loadHead.set(true);
    refresh(true);
  };
  const detail: PullRequestDetailState = {
    panel, online, headChanged, refresh, readFailed: data.error, expectedHeadSha: pinned,
    refreshing: () => data.loading() || again(), rejectHead: () => { rejected.set(true); refresh(); },
  };
  return { data, panel, known, online, identity, pinned, asked, loadNewHead, detail };
}

export function PullRequestDetail(props: DetailProps) {
  let refreshStack: (() => void) | undefined;
  let activity: PullRequestReview["activity"] | undefined;
  const state = usePullRequestState(props, { stack: () => refreshStack?.(), get activity() { return activity; } });
  const { data, panel, known, online, identity, pinned, detail } = state;
  const stack = useReviewStack(props, online, panel);
  refreshStack = stack.refresh;
  const view = computed<DetailView>(() => sectionOf(props.scopeKey) === "changes" ? "changes" : "summary");
  const seen = (name: DetailView) => computed<boolean>((before: boolean | undefined) => before || view() === name);
  const opened: Record<DetailView, () => boolean> = { summary: seen("summary"), changes: seen("changes") };
  const width = signal(0);
  const height = signal(0);
  const chrome = DetailChrome();
  const room = () => roomFor(width(), chrome?.led);
  const wide = () => room().wide;
  const tight = () => room().tight;
  const full = () => room().full;
  const jump = signal<GuideJump | undefined>(undefined);
  const openCode = (location: GuideJump) => {
    jump.set(location);
    selectSection(props.scopeKey, "changes");
  };
  const localFile = (path: string): WorkspaceSubject | undefined => {
    const thread = props.chatParent;
    const branch = panel()?.headBranch;
    return thread && branch && availableCheckout(thread) && thread.gitStatus?.branch === branch
      ? { kind: "workspace", envId: thread.envId, threadId: thread.threadId, path } : undefined;
  };
  const openFile = (path: string) => {
    if (localFile(path)) return openFileInWorkbench(path);
    const { host, repository } = props.target;
    openWebLink(`https://${host}/${repository}/blob/${pinned() ?? panel()?.headBranch}/${path.split("/").map(encodeURIComponent).join("/")}`);
  };
  const actions = props.useActions?.(detail);
  const chat = useReviewChat(props);
  const review = usePullRequestReview({
    target: () => props.target, detail,
    scope: () => reviewEntryKey({ kind: "pullRequests", target: props.target, url: props.url }),
    activityKey: identity, url: () => props.url,
    allow: () => props.allowWrite, get handoff() { return props.handoff ?? actions?.handoff; },
    get ask() {
      const handoff = props.handoff ?? actions?.handoff;
      return chat.available() ? chat.ask : handoff && askElsewhere(handoff);
    },
    onChanged: () => props.onChanged?.(), useStackMerge: () => stack.blockMerge() || actions?.blockMerge?.() === true,
  });
  activity = review.activity;
  const guides = () => settingsIn(props.target.envId).reviewGuidesEnabled;
  const writer = useGuideWriter(props, computed(() => JSON.stringify([identity(), panel()?.headSha])), online);
  const legacy = () => Boolean(actions && (!review.hasReviewData() || actions.stackMerge?.() || actions.hasOutcome?.()));
  watch(() => [detail.refreshing(), review.activity.loading()] as const, ([loading, activityLoading]) => {
    if (loading || activityLoading || !state.asked()) return;
    state.asked.set(false);
    if (!data.error() && !review.activity.error()) review.refreshed();
  });
  const unavailable = () => {
    const failure = data.failure();
    if (!online()) return t("pr.offline");
    return failure ? failureMessage(failure, props.target) : t("pr.loadFailed");
  };
  type Section = CardSection | "description" | "guide" | "activity" | "stack";
  const requested = () => sectionOf(props.scopeKey);
  const openByDefault: Record<Section, () => boolean> = {
    checks: wide, reviews: wide, labels: wide,
    description: () => true, activity: () => true, stack: () => true, guide: () => writer.guide() !== undefined && writer.guide() !== null,
  };
  const kept = (section: Section) => keptOpen(() => `${props.scopeKey} ${section}`, openByDefault[section]);
  const opens: Record<Section, ReturnType<typeof keptOpen>> = {
    checks: kept("checks"), reviews: kept("reviews"), labels: kept("labels"), description: kept("description"),
    guide: kept("guide"), activity: kept("activity"), stack: kept("stack"),
  };
  const isOpen = (section: Section) => opens[section]();
  const setOpen = (section: Section, open: boolean) => opens[section].set(open);
  const toggle = (section: Section) => opens[section].update((open) => !open);
  const places: Partial<Record<Section, ViewRef>> = {};
  const targets: Partial<Record<ReturnType<typeof sectionOf>, Section>> = { checks: "checks", reviews: "reviews", commits: "activity", guide: "guide" };
  const settle = pending();
  const scroller = signal<ScrollRef | null>(null);
  let scrollY = 0;
  const reveal = (section: Section) => {
    setOpen(section, true);
    settle.frame(() => {
      const place = places[section];
      if (!place) return;
      void Promise.all([scroller()?.measure(), place.measure()]).then(([scroll, target]) => {
        if (scroll && target) scroller()?.scrollTo({ y: Math.max(0, scrollY + target.pagePosition.y - scroll.pagePosition.y - 12), animated: false });
      });
    });
  };
  watch(computed(() => panel() && scroller() ? targets[requested()] : undefined), (section) => { if (section) reveal(section); });

  const reading = () => !panel() && online() && !data.error();
  const choose = (value: DetailView) => { jump.set(undefined); selectSection(props.scopeKey, viewSection[value]); };
  const filter = usePullRequestActivityFilter();
  const body = computed(() => review.field("body") ?? "");
  const labels = () => review.hasReviewData() ? review.labels() : props.labels ?? [];
  const added = () => panel()?.additions ?? props.additions;
  const removed = () => panel()?.deletions ?? props.deletions;
  const thing = () => pullThing({ url: props.url, number: props.target.number });
  bindCopyKeys(thing);

  const primary = () => (
    <If when={review.draft().lines.length && review.permission() && panel()?.state === "open"} else={
      <If when={legacy() && !review.overridesAction()} else={review.primary()}>{actions?.primary?.(detail)}</If>
    }>
      <ReviewSubmit review={review} trigger="primary" />
    </If>
  );
  const tightPrimary = computed(() => tight() && Boolean(panel()) && (legacy() || review.hasPrimary()));
  const card = () => <If when={panel()} else={<If when={reading()}><CardSkeleton bare={wide()} /></If>}>
    {(value) => <PullRequestCard panel={value()} review={review} labels={labels()} bare={wide()} notes={!wide() && !tight()}
      open={isOpen} toggle={toggle} rowRef={(section, row) => { places[section] = row; }} />}
  </If>;
  const sections = () => <>
    <If when={panel()} else={
      <If when={reading()} else={<ReadFailure message={unavailable()} canRetry={online()} busy={detail.refreshing()} retry={() => detail.refresh(true)} />}>
        <ReadSkeleton />
      </If>
    }>
      {(value) => <ReviewEdit label={t("pr.description")} value={body()} testID="pr-description-input" scope={review.scope()} multiline
        section={{ open: isOpen("description"), toggle: () => toggle("description") }}
        allowed={review.writable() && value().permissions?.canEdit === true} save={(next) => review.update({ body: next })}>
        <View class="group relative gap-1">
          <If when={body()} else={<Txt tone="3" size="small">{t("pr.noDescription")}</Txt>}>
            {(text) => <Clamp {...foldFor(height())} testID="pr-read-more" identity={props.url}><Markdown size="small" text={text()} onLinkPress={openWebLink} testID="pr-description" /></Clamp>}
          </If>
          <If when={review.activityValue()}>
            {(current) => <ReviewReactions values={current().reactions} allowed={review.writable()}
              save={(content, reacted) => review.react({ content, reacted })} />}
          </If>
        </View>
      </ReviewEdit>}
    </If>
    <If when={guides() && panel()}>
      <GuideSection writer={writer} url={props.url} target={props.target} open={isOpen("guide")} toggle={() => toggle("guide")}
        active={view() === "summary"} onOpen={openCode} onAsk={review.ask} sectionRef={(place) => { places.guide = place; }} />
    </If>
    <If when={stack.visible() || actions?.hasStack?.() || props.slots.stack}>
      <ReviewSection label={t("pr.stack")} open={isOpen("stack")} toggle={() => toggle("stack")}>
        {stack.render()}
        {props.slots.stack?.(detail)}
        {actions?.stack?.(detail)}
      </ReviewSection>
    </If>
    <If when={panel()}>
      <ReviewSection label={t("pr.activity")} open={isOpen("activity")} toggle={() => toggle("activity")} actions={filter.menu()}
        testID="pr-activity" sectionRef={(place) => { places.activity = place; }}>
        <CommentBox review={review} />
        <If when={review.activityValue()} else={
          <If when={review.activity.error() || !online()} else={<View class="pt-2"><ReadSkeleton timeline /></View>}>
            <View class="pt-1.5"><ReadFailure message={online() ? t("pr.loadFailed") : t("pr.offline")} canRetry={online()} busy={review.activity.loading()} retry={() => review.activity.refetch()} /></View>
          </If>
        }>
          <View class="pt-1.5"><ReviewTimeline review={review} panel={panel()} canResolve={panel()?.permissions?.canResolve} shows={filter.shows} /></View>
        </If>
      </ReviewSection>
    </If>
  </>;
  return (
    <View class="@container relative min-h-0 min-w-0 flex-1" testID="pr-panel" onLayout={({ bounds }) => { width.set(bounds.size.width); height.set(bounds.size.height); }}>
      <DetailBar joined={view() === "changes" && tightPrimary()}>
        <PageTabs<DetailView> variant="pill" label={t("nav.review")} value={view()} onChange={choose}
          options={views.map((choice) => ({ value: choice, label: viewLabel[choice](), testID: `pr-tab-${choice}` }))}
          trailing={{ changes: <If when={!tight() && typeof added() === "number" && typeof removed() === "number"}>
            <DiffCounts added={added() ?? 0} removed={removed() ?? 0} small />
          </If> }} />
        <View class="min-w-0 flex-1" />
        {props.slots.actions?.(detail)}
        <If when={full()}>{props.slots.checkout?.button(known)}</If>
        <View onTouchStart={(event) => event.stopPropagation()}>
          <RefreshButton label={t("pr.refresh")} testID="pr-refresh" offline={!online()}
            refreshing={online() && state.asked()} staleSince={data.staleSince() ?? review.activityStaleSince()}
            onPress={() => { state.asked.set(true); if (actions?.refresh) actions.refresh(); else detail.refresh(true); }} />
        </View>
        <Menu label={t("pr.options")} align="end" trigger={<MenuIconTrigger icon="more" label={t("pr.options")} testID="pr-panel-options" />}>
          <OpenOnHostItem url={props.url} />
          <HideListItem />
          <ReviewHandoff canRepair={review.canRepair()} onRepair={() => review.fix("findings")} ask={review.ask} />
          <CopyMenu entries={thingEntries(thing(), true)} />
          <If when={untracked(() => !full())}>{props.slots.checkout?.menu(known)}</If>
          <MenuSeparator />
          {actions?.changeItems?.()}
          {review.changeItems()}
          {(actions?.linkItem ?? props.slots.linkItem)?.()}
          <MenuSeparator />
          {review.endItems()}
        </Menu>
        <If when={!tight()}><View class="shrink-0 pl-1">{primary()}</View></If>
      </DetailBar>
      <If when={view() === "changes" && tightPrimary()}>
        <PanelBar><View class="min-w-0 flex-1 flex-row justify-end">{primary()}</View></PanelBar>
      </If>
      <DetailNotice headChanged={detail.headChanged()} head={pinned()} loading={state.asked()} online={online()} loadNewHead={() => { jump.set(undefined); state.loadNewHead(); }}
        text={(legacy() ? actions?.status?.() : undefined) ?? review.status()} tone={(legacy() ? actions?.statusTone?.() : undefined) ?? review.statusTone()} />
      <View class="relative min-h-0 min-w-0 flex-1">
        <If when={opened.summary()}>
          <View class="absolute inset-0" classList={{ invisible: view() !== "summary" }} disabled={view() !== "summary"} accessibilityElementsHidden={view() !== "summary"}>
            <DetailScroll testID="pr-summary" wide={wide()} scrollRef={scroller.set} onScroll={(y) => { scrollY = y; }}
              card={card} header={<PullRequestHeader target={props.target} url={props.url} title={review.field("title") ?? props.title ?? props.target.repository}
                author={props.author} updatedAt={props.updatedAt} loading={reading()} panel={panel()} snapshot={props.snapshot} review={review}
                action={tightPrimary() ? primary() : undefined} />}>
              {sections()}
            </DetailScroll>
          </View>
        </If>
        <If when={opened.changes()}>
          <View class="absolute inset-0" classList={{ invisible: view() !== "changes" }} disabled={view() !== "changes"} accessibilityElementsHidden={view() !== "changes"}>
            <PullRequestPatch jump={jump()} envId={props.target.envId} read={props.read} online={online()} head={pinned() ?? undefined} review={review}
              cacheKey={pinned() ? JSON.stringify([identity(), pinned(), panel()?.baseBranch]) : null} canResolve={panel()?.permissions?.canResolve}
              active={view() === "changes"} width={width()} onOpen={openFile} subject={localFile} />
          </View>
        </If>
      </View>
      <ReviewChat chat={chat} />
    </View>
  );
}

function DetailNotice(props: {
  headChanged: boolean; head: string | null; text?: string; tone?: "destructive" | "warning"; loading: boolean; online: boolean; loadNewHead: () => void;
}) {
  type Notice = { text: string; tone?: "destructive" | "warning"; head: boolean };
  const notice = computed<Notice | undefined>(() => {
    if (props.headChanged) return { text: t("pr.newCommits", { sha: props.head?.slice(0, 8) ?? "" }), tone: "warning", head: true };
    return props.text ? { text: props.text, tone: props.tone, head: false } : undefined;
  });
  const shown = computed<Notice | undefined>((before: Notice | undefined) => notice() ?? before);
  const testID = () => {
    if (shown()?.head) return "pr-new-commits";
    return shown()?.tone ? "pr-write-feedback" : "pr-notice";
  };
  return <Reveal open={notice() !== undefined} animate class="shrink-0" content={
    <If when={shown()}>
      {(value) => <View class="min-h-9 min-w-0 flex-row items-center gap-2 border-b border-line-1 bg-surface-1 px-3 py-1" testID={testID()}>
        <Icon name={value().tone ? "alert-circle" : "merged"} size={14} tone={value().tone ?? "3"} />
        <Txt size="small" lines={2} grow shrink tone={value().tone ?? "2"}>{value().text}</Txt>
        <If when={value().head}>
          <Button label={t("pr.loadNewCommits")} size="small" variant="outline" disabled={!props.online || props.loading} busy={props.loading} onPress={props.loadNewHead} />
        </If>
      </View>}
    </If>
  } />;
}
