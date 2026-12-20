import { computed, keymap, Scroll, signal, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { browseForge, recentForgeList, refreshForge } from "../../store/forge";
import { progressiveResource } from "../../lib/snapshot";
import { latest, task, watch } from "../../lib/reactive";
import { searchOpen } from "../../shared/dialogs";
import { pending } from "../../lib/timers";
import { forgePage } from "../../store/selection";
import { environments, projectKey, workspaces } from "../../store/session";
import type { ForgeEntryView, ForgeListFailureReason, ForgeListKind, ForgeListOptions, ForgeListView, ForgeRepositoryView } from "../../store/types";
import { DiffCounts } from "../../shared/DiffCounts";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Input } from "../../ui/Input";
import { isNarrow } from "../../ui/layout";
import { Pressable } from "../../ui/Pressable";
import { SkeletonBar, SkeletonIcon } from "../../ui/Skeleton";
import { Tip } from "../../ui/Tip";
import { VirtualRows } from "../../ui/VirtualRows";
import { LineMark, Txt } from "../../ui/Txt";
import { formatAge, tn } from "../../i18n/format";
import { openAddProject } from "../newthread/actions";
import { openSourceControlSettings } from "../settings/SettingsView";
import { pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { reviewDecisionLabels } from "../workbench/pullRequestStatus";
import { issueStateName } from "../workbench/IssuePanel";
import { ForgeFilters, ForgeHost, ForgeSort, ForgeViews } from "./Controls";
import { LabelDot } from "./ReviewFields";
import { ForgeChecks } from "./ForgeChecks";
import { issueStatus } from "./IssueStatus";
import type { IconName } from "../../ui/icons";
import { pullRequestFromUrl, reviewEntryKey, type ReviewEntry } from "./targets";
import { listGroups } from "./listGroups";
import { useForgeLiveRefresh } from "./liveRefresh";
import { PullRequestSpeedActions, usePullRequestSpeedActions } from "./PullRequestSpeedActions";
import { boundFilterText, machineLabel, preferences, repositoryKey, viewKey } from "./preferences";

import { listFailure } from "./failures";
import { scrollbarTheme } from "../../ui/scrollbar";
import { fieldFocus } from "../../ui/styles";

function rowGlyph(kind: ForgeListKind) {
  return kind === "pullRequests" ? "pull-request" : "info";
}

function Skeleton() {
  return (
    <View class="gap-2 px-1 py-1" testID="forge-loading">
      <Each of={[0, 1, 2, 3, 4]}>
        {() => <View class="h-11 flex-row items-center gap-3 px-2">
          <SkeletonIcon />
          <View class="min-w-0 flex-1 gap-2">
            <SkeletonBar class="h-2 w-[42%]" />
            <SkeletonBar fill="soft" class="h-2 w-[26%]" />
          </View>
          <SkeletonBar fill="soft" class="h-2 w-10" />
        </View>}
      </Each>
    </View>
  );
}

type EmptyKind = "offline" | "error" | "auth" | "projects" | "trackers" | "hidden" | "results" | "filtered" | "empty";

const emptyTitle: Record<EmptyKind, (kind: ForgeListKind) => string> = {
  offline: () => t("failure.disconnected"),
  error: () => t("forge.error"),
  auth: () => t("forge.signIn"),
  projects: () => t("forge.noProjects"),
  trackers: () => t("forge.noTrackers"),
  hidden: () => t("forge.hiddenProjects"),
  results: () => t("forge.noResults"),
  filtered: () => t("forge.noFiltered"),
  empty: (kind) => kind === "pullRequests" ? t("forge.noPullRequests") : t("forge.noIssues"),
};

const emptyDetail: Record<EmptyKind, (kind: ForgeListKind, query: string) => string | undefined> = {
  offline: () => undefined,
  error: () => undefined,
  auth: () => t("forge.signInDetail"),
  projects: () => t("forge.addProjectDetail"),
  trackers: () => t("forge.noTrackersDetail"),
  hidden: () => undefined,
  results: (_, query) => t("forge.noResultsDetail", { query }),
  filtered: () => t("forge.noFilteredDetail"),
  empty: (kind) => kind === "pullRequests" ? t("forge.emptyPullRequestsDetail") : t("forge.emptyIssuesDetail"),
};

function showSignIn() {
  openSourceControlSettings();
}

function EmptyList(props: {
  kind: ForgeListKind;
  state: EmptyKind;
  query: string;
  failure?: ForgeListView["failures"][number];
  refresh: () => void;
  clearSearch: () => void;
  showProjects: () => void;
}) {
  return (
    <View class="min-h-0 flex-1 items-center justify-center gap-2 px-4" testID={`forge-empty-${props.state}`}>
      <View class="mb-2 size-10 items-center justify-center rounded-(--radius-box) border border-line-1 bg-raised">
        <Icon name={props.state === "error" || props.state === "offline" ? "alert-circle" : rowGlyph(props.kind)} size={18} tone="3" />
      </View>
      <Txt size="heading" weight="semibold" shrink>{emptyTitle[props.state](props.kind)}</Txt>
      <If when={props.state === "error" && props.failure ? listFailure(props.failure) : emptyDetail[props.state](props.kind, props.query)}>
        {(detail) => <View class="max-w-[300px] items-center text-center"><Txt tone="3" lines={3} shrink>{detail()}</Txt></View>}
      </If>
      <View class="flex-row flex-wrap justify-center gap-1 pt-2">
        <If when={props.state === "projects"}>
          <Button label={t("new.addProject")} icon="plus" variant="outline" onPress={openAddProject} />
        </If>
        <If when={props.state === "auth"}>
          <Button label={t("forge.signIn")} variant="outline" onPress={showSignIn} />
        </If>
        <If when={props.state === "hidden"}>
          <Button label={t("forge.allProjects")} variant="outline" onPress={props.showProjects} />
        </If>
        <If when={props.state === "results"}>
          <Button label={t("forge.clearSearch")} variant="outline" onPress={props.clearSearch} />
        </If>
        <If when={props.state !== "offline" && props.state !== "projects" && props.state !== "trackers" && props.state !== "hidden"}>
          <Button label={props.state === "error" ? t("forge.retry") : t("forge.checkAgain")} icon="refresh" variant="outline"
            onPress={props.refresh} testID="forge-retry" />
        </If>
      </View>
    </View>
  );
}

function Row(props: { row: ForgeEntryView; kind: ForgeListKind; selected: boolean; onSelect: () => void;
  group: string; speed: ReturnType<typeof usePullRequestSpeedActions> }) {
  const isPR = () => props.kind === "pullRequests";
  const state = () => props.row.pullRequestState;
  const glyph = () => {
    const status = state();
    if (!status) return issueStatus(props.row.issueState);
    if (props.row.mergeability === "conflicting" && status === "open") return { icon: "alert-circle", tone: "destructive" } as const;
    return { icon: pullRequestIcon({ state: status }), tone: pullRequestTone({ state: status, isDraft: props.row.draft }) };
  };
  const metadata = () => [
    props.row.author,
    props.row.target.repository,
    machineLabel(props.row.target.envId),
    props.row.issueState ? issueStateName(props.row.issueState) : null,
    state() === "closed" ? t("pr.closed") : null,
    state() === "merged" ? t("pr.merged") : null,
    props.row.mergeability === "conflicting" ? t("pr.conflicts") : null,
    props.row.draft ? t("pr.draft") : props.row.headBranch,
    props.row.reviewDecision ? reviewDecisionLabels[props.row.reviewDecision]() : null,
  ].filter(Boolean).join(" · ");
  const age = () => {
    const date = Date.parse(props.row.updatedAt ?? "");
    return Number.isFinite(date) ? formatAge(date, Date.now()) : "";
  };
  return (
    <View class="min-w-0 flex-row items-center rounded-(--radius-row) hover:bg-surface-2 active:bg-surface-3"
      classList={{ "bg-surface-2": props.selected }} testID="forge-row"
      onMouseMove={(event) => props.speed.move(props.row, event)}>
      <Pressable shape="fill" selected={props.selected} label={props.row.title} testID="forge-open-row" onPress={props.onSelect}>
        <View class="min-w-0 min-h-12 flex-1 flex-row items-start gap-2 px-2.5 py-2">
          <LineMark size="code"><Icon name={glyph().icon} size={16} tone={glyph().tone} /></LineMark>
          <View class="min-w-0 flex-1 gap-0.5">
            <View class="min-w-0 flex-row items-center gap-1.5">
              <Txt size="code" tone="3">{t("pr.number", { number: props.row.target.number })}</Txt>
              <Txt weight="medium" lines={1} shrink>{props.row.title}</Txt>
              <If when={props.row.checks}>{(status) => <ForgeChecks row={props.row} status={status()} />}</If>
              <View class="min-w-0 flex-1" />
              <If when={!isPR() && props.row.assignees.length}>
                <View class="shrink-0 flex-row items-center gap-0.5" testID="forge-assignees"
                  tooltip={<Tip label={t("issue.assignees")} detail={props.row.assignees.join(", ")} />}>
                  <Icon name="agent" size={14} tone="3" />
                  <Txt size="small" tone="3" tabular>{props.row.assignees.length}</Txt>
                </View>
              </If>
              <If when={!isPR() && props.row.commentCount != null}>
                <View class="shrink-0 flex-row items-center gap-0.5" testID="forge-comment-count"
                  tooltip={<Tip label={tn("issue.commentCount", props.row.commentCount ?? 0)} />}>
                  <Icon name="chat" size={14} tone="3" />
                  <Txt size="small" tone="3" tabular>{props.row.commentCount}</Txt>
                </View>
              </If>
              <If when={isPR() && typeof props.row.additions === "number" && typeof props.row.deletions === "number"}>
                <DiffCounts added={props.row.additions ?? 0} removed={props.row.deletions ?? 0} />
              </If>
            </View>
            <View class="min-w-0 flex-row items-center gap-1.5">
              <Txt tone="3" size="small" lines={1} shrink>{metadata()}</Txt>
              <View class="min-w-0 shrink flex-row items-center gap-1">
                <Each of={props.row.labels.slice(0, 1)} key={(label) => label}>
                  {(label) => <View class="max-w-[78px] min-w-0 shrink-0 flex-row items-center gap-1 rounded-(--radius-glyph) bg-surface-2 px-1"
                    tooltip={<Tip label={label()} />}>
                    <LabelDot color={props.row.labelColors.find((item) => item.name === label())?.color} />
                    <Txt tone="2" size="kbd" lines={1} shrink>{label()}</Txt>
                  </View>}
                </Each>
                <If when={props.row.labels.length > 1}><Txt size="kbd" tone="3">{t("sidebar.git.more", { count: props.row.labels.length - 1 })}</Txt></If>
              </View>
              <View class="min-w-0 flex-1" />
              <Txt size="small" tone="3" tabular>{age()}</Txt>
            </View>
          </View>
        </View>
      </Pressable>
      <If when={isPR()}><PullRequestSpeedActions row={props.row} group={props.group} speed={props.speed} /></If>
    </View>
  );
}

const groupIcons: Partial<Record<string, IconName>> = { authored: "rename", reviewRequested: "chat", others: "pull-request" };

const needsSignIn = (reason: ForgeListFailureReason) => reason === "missingTool" || reason === "unauthenticated";
const onlineIds = () => environments().filter((env) => env.connection === "online").map((env) => env.envId);
const anyOnline = () => onlineIds().length > 0;
const anyConnecting = () => environments().some((env) => env.connection === "connecting");

type ListPosition = { filter: string; offset: number; pages: number };
const positions: Partial<Record<ForgeListKind, ListPosition>> = {};

function rowKey(row: ForgeEntryView) {
  const target = row.target;
  return JSON.stringify([target.envId, target.projectId, target.host, target.repository, target.number]);
}

function position(options: ForgeListOptions): ListPosition {
  const filter = viewKey(options);
  const previous = positions[options.kind];
  if (previous?.filter === filter) return previous;
  const next = { filter, offset: 0, pages: 1 };
  positions[options.kind] = next;
  return next;
}

class ListRefreshError extends Error {
  readonly page: ForgeListView;

  constructor(page: ForgeListView) {
    super("forge.refresh");
    this.page = page;
  }
}

function failedPage(page: ForgeListView) {
  return Boolean(page.error || page.failures.length);
}

export function ForgeListPage(props: {
  kind: ForgeListKind;
  selected?: ReviewEntry;
  onSelect: (entry: ReviewEntry) => void;
  revision: number;
  onRepositories: (repositories: ForgeRepositoryView[]) => void;
  onRows: (rows: ForgeEntryView[]) => void;
  onSpeedAction: () => void;
  onPullRequestLink: (url: string) => boolean;
}) {
  const options = () => preferences[props.kind].options();
  const initial = options();
  const settled = signal(initial);
  const reading = computed(() => position(settled()));
  const settle = pending();
  const update = (patch: Partial<ForgeListOptions>) => preferences[props.kind].options.update((old) => ({ ...old, ...patch }));
  watch(options, (value) => {
    settle.after(300, () => settled.set(value));
    return settle.cancel;
  });
  const request = computed(() => anyOnline() ? JSON.stringify([viewKey(settled()), onlineIds(),
    workspaces().map((project) => [projectKey(project), project.workspaceRoot, project.name, project.cloneStatus?.phase])]) : null);
  const generation = latest();
  let invalidating = false;
  const snapshot = computed(() => {
    const key = request();
    return key ? recentForgeList(settled().kind, key) : null;
  });
  const result = progressiveResource<{ key: string; page: ForgeListView; continuationFailed: boolean }>(request, async (key, info, show) => {
    generation();
    const options = settled();
    const pages = reading().pages;
    const manual = invalidating;
    invalidating = false;
    const saved = snapshot();
    if (saved?.fresh && !info.refetching && !manual) return { key, page: saved.value, continuationFailed: false };
    const progress = (page: ForgeListView) => {
      if (!saved && !info.refetching) show({ key, page, continuationFailed: false });
    };
    let page = await (manual ? refreshForge(options, key) : browseForge(options, key, false, progress));
    const transient = page.failures.every(({ reason }) => reason === "rateLimited" || reason === "unreachable")
      && (!page.error || page.error === "disconnected" || page.error === "remoteTimeout");
    if ((info.refetching || saved) && !page.rows.length && transient && failedPage(page)) throw new ListRefreshError(page);
    let continuationFailed = false;
    for (let index = 1; index < pages && page.hasMore && !info.signal.aborted; index++) {
      const next = await browseForge(options, key, true);
      page = next.error ? { ...page, error: next.error } : next;
      if (failedPage(next)) {
        continuationFailed = true;
        break;
      }
    }
    return { key, page, continuationFailed };
  });
  const data = () => {
    const current = result();
    const page = current && current.key === request() ? current.page : snapshot()?.value;
    if (!page) return null;
    const failure = result.error();
    if (failure instanceof ListRefreshError) {
      return { ...page, error: failure.page.error, failures: failure.page.failures, hasMore: false };
    }
    return page;
  };
  const groups = computed(() => listGroups(settled(), data()?.rows ?? [], data()?.repositories ?? []));
  const speed = usePullRequestSpeedActions(groups, settled, () => {
    props.onSpeedAction();
    refresh();
  });
  const shown = computed(() => groups().map((group) => ({ ...group, rows: speed.visible(group.rows) })).filter((group) => group.rows.length));
  watch(data, (page) => {
    if (!page) return;
    speed.reconcile(page.rows);
    if (!result.loading()) props.onRepositories(page.repositories);
    props.onRows(page.rows);
  });
  const retryMore = () => result()?.continuationFailed === true && !result.error();
  const more = task(async () => {
    const key = request();
    const previous = data();
    if (!key || !previous?.hasMore || result.loading()) return;
    const current = generation();
    const value = await browseForge(settled(), key, true);
    if (key !== request() || !current()) return;
    const continuationFailed = failedPage(value);
    if (!continuationFailed) reading().pages++;
    const page = value.error ? { ...previous, error: value.error } : value;
    result.mutate({ key, page, continuationFailed });
  });
  const refresh = () => result.refetch();
  let repositories = new Map<string, string | undefined>();
  watch(workspaces, (projects) => {
    const next = new Map(projects.map((project) => [projectKey(project), project.repositoryIdentity?.canonicalKey]));
    const changed = projects.some((project) => {
      const key = projectKey(project);
      const previous = repositories.get(key);
      return previous !== undefined && previous !== next.get(key);
    });
    repositories = next;
    if (changed && anyOnline()) refresh();
  });
  const live = useForgeLiveRefresh(props.kind, anyOnline, () => !result.loading() && !more.busy(), refresh);
  const manualRefresh = () => {
    if (!anyOnline() || result.loading() || more.busy()) return;
    invalidating = true;
    live.read();
    refresh();
  };
  let search: ViewRef | undefined;
  keymap.bind("mod+f", () => { if (!searchOpen()) search?.focus(); }, { when: "always", overFocused: true });
  const revision = props.revision;
  watch(() => props.revision, (value) => { if (value !== revision) refresh(); });
  const entry = (row: ForgeEntryView): ReviewEntry => ({ kind: props.kind, target: row.target, url: row.url, title: row.title, row });
  const selectedKey = computed(() => props.selected && reviewEntryKey(props.selected));
  const submit = () => {
    const query = options().query.trim();
    if (props.kind === "pullRequests" && pullRequestFromUrl(query) && props.onPullRequestLink(query)) {
      update({ query: "" });
    }
    settle.cancel();
    settled.set(options());
  };
  const hosts = () => [...new Set(data()?.repositories.map((repo) => repo.host) ?? [])];
  const pendingList = () => (!anyOnline() && anyConnecting())
    || (anyOnline() && result.loading() && !data());
  const state = (): EmptyKind => {
    const page = data();
    if (!anyOnline()) return "offline";
    if (!page || page.error) return "error";
    if (page.failures.length) return page.failures.every((failure) => needsSignIn(failure.reason)) ? "auth" : "error";
    if (!page.projectCount && props.kind === "pullRequests") return "projects";
    if (!page.repositories.length) return "trackers";
    if (props.kind === "issues" && page.repositories.every((repo) => settled().excludedProjects.includes(repositoryKey(repo)))) return "hidden";
    if (settled().query.trim()) return "results";
    const filter = settled();
    if (filter.projectId || filter.excludedProjects.length || filter.host || filter.state !== "open"
      || filter.involvement !== "all" || typeof filter.draft === "boolean" || filter.review || filter.checks
      || filter.author || filter.assignee || filter.labels.some(Boolean)) return "filtered";
    return "empty";
  };
  const showList = () => anyOnline() && Boolean(shown().length);
  const refreshControl = () => <IconButton icon="refresh" label={t("forge.refresh")} testID="forge-refresh" tip
    disabled={!anyOnline() || result.loading()} onPress={manualRefresh} />;
  return (
    <View class="@container min-h-0 min-w-0 flex-1" testID={`forge-page-${props.kind}`}
      onKeyDown={(event) => { live.interacted(); speed.onModifiers(event); }} onKeyUp={speed.onModifiers}
      onTouchStart={live.interacted} onMouseMove={live.interacted} onWheel={live.interacted}>
      <View class="min-w-0 gap-1.5 px-3 pb-2 pt-2">
        <View class={`min-w-0 flex-row items-center rounded-(--radius-row) border border-line-2 bg-raised px-2 py-1 ${fieldFocus}`}>
          <Icon name="search" size={14} tone="3" />
          <Input value={options().query} onChange={(query) => update({ query: boundFilterText(query) })}
            placeholder={props.kind === "pullRequests" ? t("forge.searchPullRequests") : t("forge.searchIssues")}
            testID="forge-search" inputRef={(view) => { search = view; }} autoFocus={props.kind === "pullRequests" && !isNarrow()} onSubmit={submit} />
          <If when={options().query}>
            <IconButton icon="close" label={t("forge.clearSearch")} onPress={() => update({ query: "" })} size={24} />
          </If>
        </View>
        <View class="min-w-0 flex-row flex-wrap items-center gap-1.5">
          <ForgeSort kind={props.kind} value={options().sort} onSelect={(sort) => update({ sort })} />
          <ForgeFilters kind={props.kind} options={options()} rows={data()?.rows ?? []} repositories={data()?.repositories ?? []} onChange={update} />
        <ForgeViews kind={props.kind} options={options()} onApply={(value) => preferences[props.kind].options.set(value)} />
        <If when={hosts().length > 1}>
          <ForgeHost host={options().host ?? undefined} hosts={hosts()} onSelect={(host) => update({ host })} />
        </If>
          {refreshControl()}
        </View>
      </View>
      <If when={pendingList()} else={
        <If when={showList()} else={<EmptyList kind={props.kind} state={state()} query={settled().query} failure={data()?.failures[0]}
          refresh={manualRefresh} clearSearch={() => update({ query: "" })} showProjects={() => update({ excludedProjects: [] })} />}>
          <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 flex-1" contentClass="gap-0 px-4 pb-4" testID="forge-scroll"
            onMouseUp={(event) => void speed.finish(event)} onMouseLeave={speed.leave}
            contentOffset={{ y: reading().offset }}
            onScroll={(event) => { if (forgePage() === initial.kind) reading().offset = Math.max(0, event.offset.y); }}>
            <If when={!retryMore() && (data()?.failures.length || data()?.error)}>
              <View class="mx-1 my-2 gap-1 rounded-(--radius-box) border border-line-1 bg-raised p-2.5" testID="forge-partial-error">
                <Txt tone="warning" size="small">{t("forge.partialError")}</Txt>
                <Each of={data()?.failures ?? []} key={(failure) => repositoryKey(failure.repository)}>
                  {(failure) => <Txt tone="3" size="small">{t("forge.repositoryFailure", { repository: failure().repository.name, reason: listFailure(failure()) })}</Txt>}
                </Each>
                <View class="flex-row gap-1">
                  <Button label={t("forge.retry")} testID="forge-retry" onPress={manualRefresh} />
                  <If when={data()?.failures.some((failure) => needsSignIn(failure.reason))}>
                    <Button label={t("forge.signIn")} onPress={showSignIn} />
                  </If>
                </View>
              </View>
            </If>
            <Each of={shown()} key={(group) => group.key}>
              {(group) => <View testID={`forge-group-${group().key}`}>
                <If when={group().label}>
                  <View class="flex-row items-center gap-2 px-2.5 pb-1 pt-3">
                    <Icon name={groupIcons[group().key] ?? "branch"} size={14} tone="3" />
                    <Txt tone="3" weight="medium" size="small">{group().label}</Txt>
                    <If when={props.kind === "pullRequests"}><Txt tone="3" size="small" tabular>{group().rows.length}</Txt></If>
                    <View class="h-px flex-1 bg-line-1" />
                  </View>
                </If>
                <VirtualRows each={group().rows} keyExtractor={rowKey} estimatedItemSize={55}>
                  {(row) => <Row row={row()} kind={props.kind} group={group().key} speed={speed}
                    selected={selectedKey() === reviewEntryKey(entry(row()))} onSelect={() => props.onSelect(entry(row()))} />}
                </VirtualRows>
              </View>}
            </Each>
            <If when={data()?.hasMore}>
              <View class="items-center py-3">
                <If when={retryMore()}><Txt size="small" tone="warning">{t("forge.partialError")}</Txt></If>
                <Button label={retryMore() ? t("forge.retryMore") : t("forge.more")} variant="outline"
                  testID={retryMore() ? "forge-more-retry" : "forge-more"} busy={more.busy()}
                  disabled={result.loading() || more.busy()} onPress={() => void more()} />
              </View>
            </If>
          </Scroll>
        </If>
      }>
        <View class="px-4"><Skeleton /></View>
      </If>
    </View>
  );
}
