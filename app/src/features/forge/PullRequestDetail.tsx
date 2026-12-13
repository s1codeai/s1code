import { computed, keymap, lifecycle, openUrl, resource, Scroll, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { copyText } from "../../shared/feedback";
import { DiffCounts } from "../../shared/DiffCounts";
import { isOnline, settingsIn } from "../../store/session";
import type { ForgeTargetView, PullRequestPanelLoad, PullRequestPanelTab, PullRequestPanelView } from "../../store/types";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { Markdown } from "../../ui/Markdown";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { Txt } from "../../ui/Txt";
import { openWebLink } from "../thread/open";
import { pullRequestStatus, sectionOf, selectSection } from "../workbench/pullRequestStatus";
import { GuideMenuItem, GuideTab } from "./guide/Guide";
import { useGuideWriter } from "./guide/writer";
import type { GuideJump } from "./guide/position";
import { ageOf, PullRequestCode, PullRequestRows } from "./PullRequestContent";
import { ReviewEdit } from "./ReviewFields";
import { ReviewHandoff, usePullRequestReview, type PullRequestReview } from "./PullRequestReview";
import { ReviewTimeline } from "./ReviewTimeline";
import { reviewEntryKey } from "./targets";

export type PullRequestReader = (section: PullRequestPanelTab, cursor?: string) => Promise<PullRequestPanelLoad>;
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
  handoffMenu?: (state: PullRequestDetailState) => JSX.Element;
  writeMenu?: (state: PullRequestDetailState) => JSX.Element;
  closingMenu?: (state: PullRequestDetailState) => JSX.Element;
  refresh?: () => void;
  askGuide?: (message: string) => void;
  onMenuClose?: () => void;
  stack?: (state: PullRequestDetailState) => JSX.Element;
  composer?: (state: PullRequestDetailState) => JSX.Element;
};

type DetailProps = {
  target: ForgeTargetView;
  onMaximize?: () => void;
  envId: string;
  repository: string;
  number: number;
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
  allowWrite?: boolean;
  handoff?: ((message: string) => void) | undefined;
  onChanged?: () => void;
  stackMerge?: boolean;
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
  checks: "timeline",
  reviews: "timeline",
};
const sections: Record<PullRequestDetailTab, PullRequestPanelTab | "guide"> = {
  guide: "guide",
  summary: "description",
  timeline: "checks",
  code: "changes",
};

export function usePullRequestRead(source: () => string | null, load: () => Promise<PullRequestPanelLoad>) {
  const data = resource(source, async (key) => ({ key, result: await load() }));
  const current = () => {
    const value = data();
    return !data.error() && value && value.key === source() ? value.result : undefined;
  };
  return Object.assign(current, { loading: data.loading, refetch: data.refetch });
}

function PullRequestActivity(props: {
  read: PullRequestReader;
  readKey: string | null;
  section: "reviews" | "commits";
}) {
  const pages = signal<(string | undefined)[]>([undefined]);
  const source = computed(() => props.readKey ? JSON.stringify([props.readKey, pages().at(-1)]) : null);
  const data = usePullRequestRead(source, () => props.read(props.section, pages().at(-1)));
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
          <IconButton icon="chevron-left" label={t("pr.previousPage")} testID={`pr-${props.section}-previous`}
            disabled={pages().length < 2 || data.loading()} onPress={() => pages.update((values) => values.slice(0, -1))} />
          <IconButton icon="chevron-right" label={t("pr.nextPage")} testID={`pr-${props.section}-next`}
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
  const data = resource(() => props.readKey, async (_, info) => {
    const result = await props.read("changes");
    const panel = result.panel;
    if (!panel) throw new Error("Pull request diff unavailable");
    const chunks = [panel.patch ?? ""];
    const cursors = new Set<string>();
    let cursor = panel.nextCursor;
    while (cursor && !info.signal.aborted) {
      if (cursors.has(cursor)) throw new Error("Repeated pull request diff cursor");
      cursors.add(cursor);
      const next = (await props.read("changes", cursor)).panel;
      if (!next || next.headSha !== panel.headSha) throw new Error("Pull request head changed while loading the diff");
      chunks.push(next.patch ?? "");
      cursor = next.nextCursor;
    }
    return { patch: chunks.join(""), head: panel.headSha };
  });
  const patch = () => {
    const value = data();
    return props.readKey && value && !data.error() && (!props.head || value.head === props.head) ? value : undefined;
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
  const guides = () => settingsIn(props.envId).reviewGuidesEnabled;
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
  const key = computed(() => isOnline(props.envId) ? props.readKey() : null);
  const data = usePullRequestRead(key, () => props.read("description"));
  const panel = () => data()?.panel ?? undefined;
  const activityRevision = signal(0);
  const readKey = computed(() => key() ? JSON.stringify([key(), activityRevision(), panel()?.headSha]) : null);
  const writer = useGuideWriter(props, readKey, () => tab() === "guide");
  const pinned = signal<string | null>(null);
  const codeKey = computed(() => key() ? JSON.stringify([props.scopeKey, pinned()]) : null);
  const rejected = signal(false);
  const loadHead = signal(false);
  const headChanged = () => rejected() || Boolean(panel()?.headSha && pinned() && panel()?.headSha !== pinned());
  const refresh = () => {
    data.refetch();
    activityRevision.update((value) => value + 1);
  };
  watch(computed(() => !data.loading() ? panel()?.headSha : undefined), (head) => {
    if (!head || (pinned() && !loadHead())) return;
    if (loadHead() && rejected() && pinned() === head) {
      loadHead.set(false);
      return;
    }
    pinned.set(head);
    rejected.set(false);
    loadHead.set(false);
  });
  const timer = pending();
  watch(() => tab() === "timeline" && lifecycle() !== "background" && key() !== null, (visible) => {
    if (!visible) return;
    timer.every(15_000, () => { if (!data.loading()) data.refetch(); });
    return timer.cancel;
  });
  const detailState = { panel, refreshing: data.loading, headChanged, expectedHeadSha: pinned, refresh,
    rejectHead: () => { rejected.set(true); refresh(); } };
  const review = usePullRequestReview({
    target: () => props.target, detail: detailState, scope: () => props.target
      ? reviewEntryKey({ kind: "pullRequests", target: props.target, url: props.url }) : props.scopeKey,
    activityKey: computed(() => props.target && readKey() ? readKey() : null), url: () => props.url,
    allow: () => props.allowWrite !== false, get handoff() { return props.handoff; },
    onChanged: () => props.onChanged?.(), useStackMerge: () => props.stackMerge === true,
  });
  const modern = () => Boolean(props.target && panel()?.permissions);
  const oldPrimary = () => Boolean(actions && (!modern() || (props.stackMerge && panel()?.focus === "ready")));
  const unavailable = () => readMessage(Boolean(key()), data.loading());
  const actions = props.useActions?.(detailState);
  keymap.bind("mod+shift+c", () => copyText(props.url));
  return (
    <View class="min-h-0 min-w-0 flex-1" testID="pr-panel">
      <View class="shrink-0 gap-2 px-4 pb-2 pt-2">
        <View class="min-w-0 flex-row flex-wrap items-center gap-1">
          <If when={props.onBack}>
            <Button icon="arrow-left" label={t("workbench.linked")} size="small" testID="pr-back-linked" onPress={props.onBack} />
          </If>
          <Txt size="small" tone="3" grow shrink lines={1}>{t("forge.crumb", { repository: props.repository, key: t("pr.number", { number: props.number }) })}</Txt>
          <IconButton icon="external" label={t("pr.openOnGitHub")} testID="pr-open-web" tip onPress={() => void openUrl(props.url)} />
          <If when={props.onCollapse}>
            <IconButton icon="workbench" label={t("workbench.hide")} testID="pr-collapse" tip onPress={props.onCollapse} />
          </If>
        </View>
        <ReviewEdit label={t("review.editTitle")} value={panel()?.title ?? ""} testID="pr-title-input"
          allowed={review.writable() && panel()?.permissions?.canEdit === true} save={(title) => review.update({ title: title.trim() })}>
          <Txt size="heading" weight="semibold" lines={3} testID="pr-title">{panel()?.title ?? props.title ?? props.repository}</Txt>
        </ReviewEdit>
        <View class="min-w-0 flex-row flex-wrap items-center gap-1.5">
          <If when={[panel()?.author ?? props.author, ageOf(panel()?.updatedAt ?? props.updatedAt)].filter(Boolean).join(" · ")}>
            {(meta) => <Txt size="small" tone="3" shrink>{meta()}</Txt>}
          </If>
          <If when={panel()}>
            {(value) => <Txt size="small" tone="3" shrink lines={2}>{t("pr.branchComparison", { base: value().baseBranch, head: value().headBranch })}</Txt>}
          </If>
          <If when={typeof panel()?.changedFiles === "number"}>
            <Txt size="small" tone="3">{tn("thread.filesChanged", panel()?.changedFiles ?? 0)}</Txt>
          </If>
          <If when={typeof (panel()?.additions ?? props.additions) === "number" && typeof (panel()?.deletions ?? props.deletions) === "number"}>
            <DiffCounts added={panel()?.additions ?? props.additions ?? 0} removed={panel()?.deletions ?? props.deletions ?? 0} />
          </If>
        </View>
        <If when={headChanged()}>
          <View class="flex-row flex-wrap items-center gap-1 rounded-lg bg-surface-2 px-2 py-1" testID="pr-new-commits">
            <Txt grow shrink size="small">{t("pr.newCommits", { sha: pinned()?.slice(0, 8) ?? "" })}</Txt>
            <Button label={t("pr.loadNewCommits")} size="small" variant="outline" onPress={() => {
              jump.set(undefined);
              const latest = panel()?.headSha;
              if (latest && latest !== pinned()) {
                pinned.set(latest);
                rejected.set(false);
              } else loadHead.set(true);
              refresh();
            }} />
          </View>
        </If>
        <View class="min-w-0 flex-row flex-wrap items-center gap-1">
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
          <Menu label={t("pr.options")} align="end"
            onOpenChange={(open) => { if (!open) { actions?.onMenuClose?.(); review.menuClosed(); } }}
            trigger={<MenuIconTrigger icon="more" label={t("pr.options")} testID="pr-panel-options" />}>
            {props.slots.linkMenu?.(detailState)}
            {actions?.linkMenu?.(detailState)}
            <MenuItem label={t("pr.refresh")} icon="refresh" testID="pr-refresh"
              disabled={!key() || data.loading()} onSelect={actions?.refresh ?? refresh} />
            {props.slots.handoffMenu?.(detailState)}
            <If when={props.handoff} else={actions?.handoffMenu?.(detailState)}>
              <ReviewHandoff url={props.url} handoff={props.handoff} />
            </If>
            <GuideMenuItem writer={writer} />
            {props.slots.writeMenu?.(detailState)}
            <If when={modern()} else={actions?.writeMenu?.(detailState)}>{review.writeMenu()}</If>
            <MenuSeparator />
            <MenuItem label={t("pr.openOnGitHub")} icon="external" onSelect={() => void openUrl(props.url)} />
            <MenuItem label={t("pr.copyLink")} icon="copy" testID="pr-copy-link" hint={keymap.label("mod+shift+c")}
              onSelect={() => copyText(props.url)} />
            {review.closingMenu()}
            {props.slots.closingMenu?.(detailState)}
            {actions?.closingMenu?.(detailState)}
          </Menu>
        </View>
      </View>
      <View class="shrink-0 flex-row flex-wrap items-center gap-1 border-b border-line-1 px-3 py-1">
        <Each of={tabs()} key={(choice) => choice}>
          {(choice) => <Button size="small" label={tabLabel[choice()]()} testID={`pr-tab-${choice()}`}
            selected={tab() === choice()} onPress={() => { jump.set(undefined); selectSection(props.scopeKey, sections[choice()]); }} />}
        </Each>
        <If when={panel()}>
          {(value) => <Txt size="small" tone="3" shrink lines={1} testID="pr-status-summary">{pullRequestStatus(value())}</Txt>}
        </If>
      </View>
      {props.slots.stack?.(detailState)}
      {actions?.stack?.(detailState)}
      <If when={tab() === "guide"}>
        <GuideTab writer={writer} url={props.url} target={props.target} onOpen={openCode} onAsk={actions?.askGuide} />
      </If>
      <If when={tab() === "code"} else={
        <If when={tab() !== "guide"}><Scroll class="min-h-0 flex-1" contentClass="gap-4 px-4 py-3">
          <If when={tab() === "summary"} else={
            <>
              <If when={review.activityValue()} else={<PullRequestActivity read={props.read} readKey={readKey()} section="commits" />}>
                <ReviewTimeline review={review} canResolve={panel()?.permissions?.canResolve} />
              </If>
              <If when={panel()}>
                {(value) => <View class="gap-1 border-t border-line-1 pt-3">
                  <Txt size="small" weight="medium">{t("pr.checks")}</Txt>
                  <PullRequestRows panel={value()} section="checks" />
                </View>}
              </If>
            </>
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
                allowed={review.writable() && value().permissions?.canEdit === true} save={(body) => review.update({ body })}>
                <If when={value().body} else={<Txt tone="3" size="small">{t("pr.noDescription")}</Txt>}>
                  {(body) => <Markdown text={body()} onLinkPress={openWebLink} testID="pr-description" />}
                </If>
              </ReviewEdit>}
            </If>
          </If>
          <If when={review.activityValue()} else={<PullRequestActivity read={props.read} readKey={readKey()} section="reviews" />}>
            <If when={tab() === "summary"}><ReviewTimeline review={review} summary /></If>
          </If>
        </Scroll></If>
      }>
        <PullRequestPatch jump={jump()} envId={props.envId} read={props.read} readKey={codeKey()} head={pinned() ?? undefined} review={review} canResolve={panel()?.permissions?.canResolve} />
      </If>
      {review.composer()}
      {props.slots.composer?.(detailState)}
    </View>
  );
}
