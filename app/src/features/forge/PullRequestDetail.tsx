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
import type { ForgeTargetView, PullRequestPanelLoad, PullRequestPanelTab, PullRequestPanelView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Kbd } from "../../ui/Kbd";
import { Segmented } from "../../ui/Segmented";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { IconButton } from "../../ui/IconButton";
import { Markdown } from "../../ui/Markdown";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { Txt } from "../../ui/Txt";
import { openWebLink } from "../thread/open";
import { pullRequestStatus, sectionOf, selectSection } from "../workbench/pullRequestStatus";
import { GuideMenuItem, GuideTab } from "./guide/Guide";
import { useGuideWriter } from "./guide/writer";
import type { GuideJump } from "./guide/position";
import { PullRequestCode } from "./PullRequestCode";
import { checksAppearance } from "./ForgeChecks";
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
  refresh: () => void;
  headChanged: () => boolean;
  expectedHeadSha: () => string | null;
  rejectHead: () => void;
};

export type PullRequestDetailSlots = {
  primary?: (state: PullRequestDetailState) => JSX.Element;
  afterPrimary?: (state: PullRequestDetailState) => JSX.Element;
  actions?: (state: PullRequestDetailState) => JSX.Element;
  linkMenu?: (state: PullRequestDetailState) => JSX.Element;
  writeMenu?: (state: PullRequestDetailState) => JSX.Element;
  closingMenu?: (state: PullRequestDetailState) => JSX.Element;
  refresh?: () => void;
  handoff?: (message: string) => void;
  onMenuClose?: () => void;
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
  onBack?: () => void;
  onCollapse?: () => void;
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
  const current = () => {
    const rejected = failure();
    if (rejected && hidesPanel(rejected)) return undefined;
    return data();
  };
  return Object.assign(current, { loading: data.loading, refetch: data.refetch, failure, error: data.error });
}

function PullRequestActivity(props: {
  read: PullRequestReader;
  readKey: string | null;
  section: "reviews" | "commits";
}) {
  const pages = signal<(string | undefined)[]>([undefined]);
  const source = computed(() => props.readKey ? JSON.stringify([props.readKey, props.section, pages().at(-1)]) : null);
  const data = usePullRequestRead(source, (key) => props.read(props.section, pages().at(-1), key));
  const next = () => data()?.panel?.nextCursor;
  return (
    <View class="gap-1 border-t border-line-1 pt-3">
      <Txt size="small" weight="medium">{props.section === "reviews" ? t("pr.reviews") : t("pr.commits")}</Txt>
      <If when={data()?.panel} else={
        <View class="flex-row flex-wrap items-center gap-2">
          <Txt tone="3" size="small">{data.loading() ? t("pr.loading") : t("pr.loadFailed")}</Txt>
          <If when={props.readKey && !data.loading()}><Button size="small" label={t("forge.retry")} onPress={() => data.refetch()} /></If>
        </View>
      }>
        {(panel) => <PullRequestRows panel={panel()} section={props.section} />}
      </If>
      <If when={pages().length > 1 || next()}>
        <View class="flex-row gap-1">
          <IconButton icon="chevron-left" size={24} iconSize={14} label={t("pr.previousPage")} testID={`pr-${props.section}-previous`}
            disabled={pages().length < 2 || data.loading()} onPress={() => pages.update((values) => values.slice(0, -1))} />
          <IconButton icon="chevron-right" size={24} iconSize={14} label={t("pr.nextPage")} testID={`pr-${props.section}-next`}
            disabled={!next() || data.loading()} onPress={() => {
              const cursor = next();
              if (cursor) pages.update((values) => [...values, cursor]);
            }} />
        </View>
      </If>
    </View>
  );
}

function readMessage(online: boolean, loading: boolean) {
  if (!online) return t("pr.offline");
  return loading ? t("pr.loading") : t("pr.loadFailed");
}

function PullRequestPatch(props: {
  envId: string; read: PullRequestReader; readKey: string | null; head?: string; review: PullRequestReview; canResolve?: boolean; jump?: GuideJump;
}) {
  const data = resource(() => props.readKey, async (scope, info) => {
    const head = props.head;
    const chunks: string[] = [];
    const cursors = new Set<string>();
    let cursor: string | undefined;
    do {
      const key = JSON.stringify([scope, "changes", cursor]);
      const saved = info.refetching ? undefined : recentPullRequest(key);
      const result = saved?.fresh && saved.value.panel?.headSha === head
        ? saved.value : await props.read("changes", cursor, key);
      const panel = result.panel;
      if (!panel) throw new Error("Pull request diff unavailable");
      if (panel.headSha !== head) throw new Error("Pull request head changed while loading the diff");
      chunks.push(panel.patch ?? "");
      cursor = panel.nextCursor ?? undefined;
      if (cursor && cursors.has(cursor)) throw new Error("Repeated pull request diff cursor");
      if (cursor) cursors.add(cursor);
    } while (cursor && !info.signal.aborted);
    return { patch: chunks.join(""), head, scope };
  });
  const patch = () => {
    const value = data();
    return value && value.scope === props.readKey && !data.error() && value.head === props.head ? value : undefined;
  };
  return (
    <If when={patch()} else={
      <View class="items-start gap-2 px-4 py-3">
        <Txt tone="3" size="small">{readMessage(Boolean(props.readKey), data.loading())}</Txt>
        <If when={props.readKey && !data.loading()}><Button label={t("forge.retry")} onPress={() => data.refetch()} /></If>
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
  const key = computed(() => isOnline(props.target.envId) ? props.readKey() : null);
  const identity = computed(() => JSON.stringify([props.scopeKey, props.target.projectId]));
  const data = usePullRequestRead(key, (id) => props.read("description", undefined, id), identity);
  const panel = () => data()?.panel ?? undefined;
  const activityRevision = signal(0);
  const readKey = computed(() => key() ? JSON.stringify([key(), activityRevision(), panel()?.headSha]) : null);
  const writer = useGuideWriter(props, readKey, () => tab() === "guide");
  const pinned = signal<string | null>(null);
  const codeKey = computed(() => key() && pinned() ? JSON.stringify([identity(), pinned(), panel()?.baseBranch]) : null);
  const activityKey = computed(() => codeKey() && panel()?.permissions && panel()?.headSha === pinned()
    ? JSON.stringify([codeKey(), activityRevision(), panel()?.version]) : null);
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
  const refresh = () => {
    data.refetch();
    stack.refresh();
    activityRevision.update((value) => value + 1);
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
  watch(() => tab() === "timeline" && lifecycle() !== "background" && key() !== null, (visible) => {
    if (!visible) return;
    timer.every(65_000, () => { if (!data.loading()) data.refetch(); });
    return timer.cancel;
  });
  const detailState = { panel, refreshing: data.loading, headChanged, expectedHeadSha: pinned, refresh,
    rejectHead: () => { rejected.set(true); refresh(); } };
  const actions = props.useActions?.(detailState);
  const recentPost = signal<{ body: string; previous: ReadonlySet<string> } | null>(null);
  const review = usePullRequestReview({
    target: () => props.target, detail: detailState,
    scope: () => reviewEntryKey({ kind: "pullRequests", target: props.target, url: props.url }),
    activityKey, url: () => props.url,
    allow: () => props.allowWrite && !data.error() && !!key(), get handoff() { return props.handoff ?? actions?.handoff; },
    onChanged: () => props.onChanged?.(), useStackMerge: () => stack.blockMerge() || actions?.blockMerge?.() === true,
    onCommentPosted: (body, previous) => {
      recentPost.set({ body, previous });
      selectSection(props.scopeKey, "commits");
    },
  });
  const modern = review.hasReviewData;
  const oldPrimary = () => Boolean(actions && (!modern() || (actions.stackMerge?.() && panel()?.focus === "ready")));
  const unavailable = () => {
    const failure = data.failure();
    return key() && failure && !data.loading() ? failureMessage(failure, props.target) : readMessage(Boolean(key()), data.loading());
  };
  const checkStyle = () => {
    const state = panel()?.checksState;
    return state ? checksAppearance[state] : { icon: "info", tone: "3" } as const;
  };
  const number = () => t("pr.number", { number: props.target.number });
  const title = () => panel()?.title ?? props.title ?? props.target.repository;
  const descriptionOpen = signal(true);
  const checksOverride = signal<boolean | null>(null);
  const failing = () => panel()?.checks.some(failingCheck) === true;
  const checksOpen = () => checksOverride() ?? (failing() || sectionOf(props.scopeKey) === "checks");
  const checkScroll = pending();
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
  keymap.bind("mod+shift+c", () => copyText(props.url));
  keymap.bind("mod+shift+k", () => copyText(number()));
  return (
    <View class="@container min-h-0 min-w-0 flex-1" testID="pr-panel">
      <View class="shrink-0 gap-1 px-4 pb-2 pt-2">
        <If when={props.onBack}>
          <View class="flex-row items-center justify-between">
            <Button icon="arrow-left" label={t("workbench.linked")} size="small" testID="pr-back-linked" onPress={props.onBack} />
            <If when={props.onCollapse}>
              <IconButton icon="workbench" label={t("workbench.hide")} testID="pr-collapse" tip onPress={props.onCollapse} />
            </If>
          </View>
        </If>
        <View class="min-w-0 flex-row items-center gap-1">
          <Pressable shape="link" opensUrl label={t("pr.openOnGitHub")} testID="pr-open-web"
            tooltip={<Tip label={t("pr.openOnGitHub")} detail={props.target.repository} />} onPress={() => void openUrl(props.url)}>
            <View class="min-w-0 shrink flex-row items-center gap-1">
              <Txt size="small" tone="2" lines={1} shrink>{props.target.repository}</Txt>
              <Txt size="code" tone="2">{number()}</Txt>
              <Icon name="external" size={14} tone="3" />
            </View>
          </Pressable>
          <View class="min-w-0 flex-1" />
          {props.slots.actions?.(detailState)}
          {props.slots.primary?.(detailState)}
          <If when={modern()}>{review.approve()}</If>
          <If when={oldPrimary()} else={<If when={modern()}>{review.primary()}</If>}>{actions?.primary?.(detailState)}</If>
          <If when={!modern() && !actions && (panel()?.state === "merged" || panel()?.state === "closed")}>
            <Txt size="small" weight="medium" tone={panel()?.state === "merged" ? "merged" : "3"}>
              {panel()?.state === "merged" ? t("pr.merged") : t("pr.closed")}
            </Txt>
          </If>
          {props.slots.afterPrimary?.(detailState)}
          <Menu label={t("pr.options")} align="end" wide
            onOpenChange={(open) => { if (!open) { actions?.onMenuClose?.(); review.menuClosed(); } }}
            trigger={<MenuIconTrigger icon="more" label={t("pr.options")} testID="pr-panel-options" />}>
            {props.slots.linkMenu?.(detailState)}
            {actions?.linkMenu?.(detailState)}
            <MenuItem label={t("pr.refresh")} icon="refresh" testID="pr-refresh"
              disabled={!key() || data.loading()} onSelect={actions?.refresh ?? refresh} />
            <ReviewHandoff canRepair={review.canRepair()} onRepair={() => review.repair("findings")} handoff={review.handoff} inThread={!!props.onBack} />
            <GuideMenuItem writer={writer} />
            {props.slots.writeMenu?.(detailState)}
            <If when={modern()} else={actions?.writeMenu?.(detailState)}>{review.writeMenu()}</If>
            <MenuSeparator />
            <MenuItem label={t("pr.openOnGitHub")} icon="external" onSelect={() => void openUrl(props.url)} />
            <MenuItem label={t("pr.copyLink")} icon="copy" testID="pr-copy-link" trailing={<Kbd keys="mod+shift+c" />}
              onSelect={() => copyText(props.url)} />
            <MenuItem label={t("forge.copyPrNumber")} icon="copy" testID="pr-copy-number" trailing={<Kbd keys="mod+shift+k" />}
              onSelect={() => copyText(number())} />
            {review.closingMenu()}
            {props.slots.closingMenu?.(detailState)}
            {actions?.closingMenu?.(detailState)}
          </Menu>
        </View>
        <ReviewEdit label={t("review.editTitle")} value={title()} testID="pr-title-input"
          allowed={review.writable() && panel()?.permissions?.canEdit === true} save={(value) => review.update({ title: value.trim() })}>
          <Txt size="heading" weight="semibold" lines={1} grow shrink testID="pr-title">{title()}</Txt>
        </ReviewEdit>
        <View class="min-w-0 flex-row items-center gap-1">
          <Txt size="small" tone="3" grow shrink lines={1}>
            {[panel()?.author ?? props.author, ageOf(panel()?.updatedAt ?? props.updatedAt)].filter(Boolean).join(" · ")}
          </Txt>
          <CopyDetail text={`gh pr checkout ${props.target.number}`} label={t("forge.copyCheckout")} />
        </View>
        <If when={panel()}>
          {(value) => <View class="min-w-0 flex-row items-center gap-1"
            accessibilityLabel={t("pr.branchComparison", { base: value().baseBranch, head: value().headBranch })}>
            <Txt size="code" tone="3" shrink lines={1} middle>{value().baseBranch}</Txt>
            <Icon name="arrow-left" size={14} tone="3" />
            <CopyDetail text={value().headBranch} label={t("forge.copyHead")} />
            <View class="min-w-0 flex-1" />
            <If when={typeof value().changedFiles === "number"}>
              <Txt size="small" tone="3">{tn("thread.filesChanged", value().changedFiles ?? 0)}</Txt>
            </If>
            <If when={typeof (value().additions ?? props.additions) === "number" && typeof (value().deletions ?? props.deletions) === "number"}>
              <DiffCounts added={value().additions ?? props.additions ?? 0} removed={value().deletions ?? props.deletions ?? 0} />
            </If>
          </View>}
        </If>
        <If when={headChanged()}>
          <View class="flex-row flex-wrap items-center gap-1 rounded-(--radius-box) bg-surface-2 px-2 py-1" testID="pr-new-commits">
            <Txt grow shrink size="small">{t("pr.newCommits", { sha: pinned()?.slice(0, 8) ?? "" })}</Txt>
            <Button label={t("pr.loadNewCommits")} size="small" variant="outline" onPress={() => {
              jump.set(undefined);
              const latest = panel()?.headSha;
              if (latest && latest !== pinned()) {
                pinned.set(latest);
                watchedChange.set(null);
                rejected.set(false);
              } else loadHead.set(true);
              refresh();
            }} />
          </View>
        </If>
      </View>
      <View class="shrink-0 flex-row flex-wrap items-center justify-between gap-1 border-b border-line-1 px-3 py-1">
        <Segmented<PullRequestDetailTab> label={t("nav.review")} value={tab()} onChange={choose}
          options={tabs().map((choice) => ({ value: choice, label: tabLabel[choice](), testID: `pr-tab-${choice}` }))} />
        <If when={panel()}>
          {(value) => <View class="min-w-0 shrink flex-row" tooltip={<Tip label={pullRequestStatus(value())} />}>
            <Pressable shape="chip" label={t("pr.checks")} testID="pr-open-checks" onPress={revealChecks}>
              <View class="min-w-0 shrink flex-row items-center gap-1">
                <Icon name={checkStyle().icon} size={14} tone={checkStyle().tone} />
                <Txt size="small" tone="2" shrink lines={1} testID="pr-status-summary">{value().state === "open" ? checksSummary(value().checks) : pullRequestStatus(value())}</Txt>
              </View>
            </Pressable>
          </View>}
        </If>
      </View>
      <If when={panel() && (data.error() || !key() || data.loading())}>
        <View class="flex-row items-center gap-1 px-4">
          <Txt tone="3" size="small" shrink>{unavailable()}</Txt>
          <If when={key() && !data.loading()}><Button size="small" label={t("forge.retry")} onPress={refresh} /></If>
        </View>
      </If>
      <If when={panel() && !data.error()}>{review.feedback()}</If>
      {stack.render()}
      {props.slots.stack?.(detailState)}
      {actions?.stack?.(detailState)}
      <If when={tab() === "guide"}>
        <GuideTab writer={writer} url={props.url} target={props.target} onOpen={openCode} onAsk={review.handoff} />
      </If>
      <If when={tab() === "code"} else={
        <If when={tab() !== "guide"}><Scroll scrollbar={scrollbarTheme} smoothWheel ref={(view) => { scroller = view; }} onScroll={({ offset }) => { scrollY = offset.y; }}
          class="min-h-0 flex-1" contentClass="gap-3 px-4 py-3">
          <If when={tab() === "summary"} else={
            <If when={review.activityValue()} else={<If when={panel() && !modern()}><PullRequestActivity read={props.read} readKey={readKey()} section="commits" /></If>}>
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
            <If when={panel()} else={<View class="items-start gap-2">
              <Txt size="small" tone="3">{unavailable()}</Txt>
              <If when={key() && !data.loading()}><Button label={t("forge.retry")} onPress={refresh} /></If>
            </View>}>
              {(value) => <ReviewEdit label={t("pr.description")} value={value().body ?? ""} testID="pr-description-input" multiline
                section={{ open: descriptionOpen(), toggle: () => descriptionOpen.update((value) => !value) }}
                allowed={review.writable() && value().permissions?.canEdit === true} save={(body) => review.update({ body })}>
                <If when={value().body} else={<Txt tone="3" size="small">{t("pr.noDescription")}</Txt>}>
                  {(body) => <Markdown text={body()} onLinkPress={openWebLink} testID="pr-description" />}
                </If>
              </ReviewEdit>}
            </If>
            <If when={panel()}>
              {(value) => <ReviewSection label={t("pr.checks")} open={checksOpen()} toggle={() => checksOverride.set(!checksOpen())}
                sectionRef={(view) => { section = view; }} testID="pr-checks-section">
                <PullRequestRows panel={value()} section="checks" onFixCheck={review.canRepair() ? (check) => review.repair({ check }) : undefined} />
              </ReviewSection>}
            </If>
          </If>
          <If when={review.activityValue()} else={<If when={panel() && !modern()}><PullRequestActivity read={props.read} readKey={readKey()} section="reviews" /></If>}>
            <If when={tab() === "summary"}><ReviewTimeline review={review} summary canResolve={panel()?.permissions?.canResolve} /></If>
          </If>
        </Scroll></If>
      }>
        <PullRequestPatch jump={jump()} envId={props.target.envId} read={props.read} readKey={codeKey()} head={pinned() ?? undefined} review={review} canResolve={panel()?.permissions?.canResolve} />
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
      <Txt size="code" tone="2" lines={1} shrink middle>{props.text}</Txt>
      <Icon name={feedback.copied() ? "check" : "copy"} size={14} tone="3" />
    </View>
  </Pressable>;
}
