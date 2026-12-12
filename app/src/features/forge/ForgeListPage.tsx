import { computed, keymap, resource, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { browseForge } from "../../store/forge";
import { latest, task, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { environments, workspaces } from "../../store/session";
import type { ForgeEntryView, ForgeListFailureReason, ForgeListKind, ForgeListOptions, ForgeListView } from "../../store/types";
import { searchOpen } from "../../shared/dialogs";
import { shortcuts } from "../../shared/shortcuts";
import { DiffCounts } from "../../shared/DiffCounts";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Input } from "../../ui/Input";
import { isNarrow, isWide } from "../../ui/layout";
import { Pressable } from "../../ui/Pressable";
import { Sheet } from "../../ui/Sheet";
import { Txt } from "../../ui/Txt";
import { formatAge } from "../../i18n/format";
import { openAddProject } from "../newthread/actions";
import { openSourceControlSettings } from "../settings/SettingsView";
import { MainTitleBar } from "../shell/Chrome";
import { leaveForgePage } from "../shell/navigation";
import { pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { issueStateName } from "../workbench/IssuePanel";
import { ForgeFilters, ForgeHost, ForgeSort, ForgeViews } from "./Controls";
import { ForgeChecks, ForgeDetail } from "./Details";
import { listTitle, machineLabel, preferences, repositoryKey, viewKey } from "./preferences";

const failedLabels: Record<ForgeListFailureReason, () => string> = {
  missingTool: () => t("prThread.missingTool"),
  unauthenticated: () => t("forge.signInDetail"),
  forbidden: () => t("forge.forbidden"),
  notFound: () => t("forge.notFound"),
  rateLimited: () => t("issue.rateLimited"),
  unreachable: () => t("forge.unreachable"),
  invalid: () => t("forge.invalidResponse"),
};

function rowGlyph(kind: ForgeListKind) {
  return kind === "pullRequests" ? "pull-request" : "info";
}

function Skeleton() {
  return (
    <View class="gap-2 px-1 py-1" testID="forge-loading">
      <Each of={[0, 1, 2, 3, 4]}>
        {() => <View class="h-11 flex-row items-center gap-3 border-b border-line-1 px-2">
          <View class="size-4 rounded-md bg-surface-3" />
          <View class="min-w-0 flex-1 gap-2">
            <View class="h-2 w-[42%] rounded-full bg-surface-3" />
            <View class="h-2 w-[26%] rounded-full bg-surface-2" />
          </View>
          <View class="h-2 w-10 rounded-full bg-surface-2" />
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
  failure?: ForgeListFailureReason;
  refresh: () => void;
  clearSearch: () => void;
  showProjects: () => void;
}) {
  return (
    <View class="min-h-0 flex-1 items-center justify-center gap-2 px-4" testID={`forge-empty-${props.state}`}>
      <View class="mb-2 size-10 items-center justify-center rounded-xl border border-line-1 bg-raised">
        <Icon name={props.state === "error" || props.state === "offline" ? "alert-circle" : rowGlyph(props.kind)} size={18} tone="3" />
      </View>
      <Txt size="heading" weight="semibold" shrink>{emptyTitle[props.state](props.kind)}</Txt>
      <If when={props.state === "error" && props.failure ? failedLabels[props.failure]() : emptyDetail[props.state](props.kind, props.query)}>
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

function Row(props: { row: ForgeEntryView; kind: ForgeListKind; selected: boolean; onSelect: () => void }) {
  const glyphTone = () => {
    if (props.row.issueState) return props.row.issueState.category === "open" ? "success" : "3";
    const state = props.row.pullRequestState;
    return state ? pullRequestTone({ state, isDraft: props.row.draft }) : "3";
  };
  const metadata = () => [
    `${props.row.target.repository} #${props.row.target.number}`,
    machineLabel(props.row.target.envId),
    props.row.author,
    props.row.issueState ? issueStateName(props.row.issueState) : null,
    props.row.labels.join(", "),
  ].filter(Boolean).join(" · ");
  const age = () => {
    const date = Date.parse(props.row.updatedAt ?? "");
    return Number.isFinite(date) ? formatAge(date, Date.now()) : "";
  };
  return (
    <View class="min-w-0 flex-row items-center border-b border-line-1 hover:bg-surface-1 active:bg-surface-2"
      classList={{ "bg-surface-2": props.selected }} testID="forge-row">
      <Pressable shape="fill" selected={props.selected} label={props.row.title} testID="forge-open-row" onPress={props.onSelect}>
        <View class="min-w-0 flex-1 flex-row items-center gap-2.5 px-2.5 py-2">
          <Icon name={props.row.pullRequestState ? pullRequestIcon({ state: props.row.pullRequestState }) : rowGlyph(props.kind)} size={16} tone={glyphTone()} />
          <View class="min-w-0 flex-1 gap-0.5">
            <Txt weight="medium" lines={1}>{props.row.title}</Txt>
            <Txt tone="3" size="small" lines={1}>{metadata()}</Txt>
          </View>
          <If when={!isNarrow() && typeof props.row.additions === "number" && typeof props.row.deletions === "number"}>
            <DiffCounts added={props.row.additions ?? 0} removed={props.row.deletions ?? 0} />
          </If>
          <If when={!isNarrow()}><Txt size="small" tone="3" tabular>{age()}</Txt></If>
        </View>
      </Pressable>
      <If when={props.row.checks}>{(status) => <ForgeChecks row={props.row} status={status()} />}</If>
    </View>
  );
}

const needsSignIn = (reason: ForgeListFailureReason) => reason === "missingTool" || reason === "unauthenticated";
const onlineIds = () => environments().filter((env) => env.connection === "online").map((env) => env.envId);
const anyOnline = () => onlineIds().length > 0;
const anyConnecting = () => environments().some((env) => env.connection === "connecting");

type ListPosition = { filter: string; selected: string | null; offset: number; pages: number };
const positions: Partial<Record<ForgeListKind, ListPosition>> = {};

function rowKey(row: ForgeEntryView) {
  const target = row.target;
  return JSON.stringify([target.envId, target.projectId, target.host, target.repository, target.number]);
}

function position(options: ForgeListOptions): ListPosition {
  const filter = viewKey(options);
  const previous = positions[options.kind];
  if (previous?.filter === filter) return previous;
  const next = { filter, selected: null, offset: 0, pages: 1 };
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

export function ForgeListPage(props: { kind: ForgeListKind }) {
  const options = () => preferences[props.kind].options();
  const initial = options();
  const settled = signal(initial);
  const settle = pending();
  const update = (patch: Partial<ForgeListOptions>) => preferences[props.kind].options.update((old) => ({ ...old, ...patch }));
  watch(options, (value) => {
    settle.after(250, () => settled.set(value));
    return settle.cancel;
  });
  const request = computed(() => anyOnline() ? JSON.stringify([viewKey(settled()), onlineIds(),
    workspaces().map((project) => [project.envId, project.projectId, project.workspaceRoot, project.name])]) : null);
  const generation = latest();
  const result = resource(request, async (key, info) => {
    generation();
    const options = settled();
    const pages = position(options).pages;
    let page = await browseForge(options);
    if (info.refetching && !page.rows.length && failedPage(page)) throw new ListRefreshError(page);
    let continuationFailed = false;
    for (let index = 1; index < pages && page.hasMore && !info.signal.aborted; index++) {
      const next = await browseForge(options, true);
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
    if (!current || current.key !== request()) return null;
    const failure = result.error();
    if (failure instanceof ListRefreshError) {
      return { ...current.page, error: failure.page.error, failures: failure.page.failures, hasMore: false };
    }
    return current.page;
  };
  const retryMore = () => result()?.continuationFailed === true && !result.error();
  const more = task(async () => {
    const key = request();
    const previous = data();
    if (!key || !previous?.hasMore || result.loading()) return;
    const current = generation();
    const value = await browseForge(settled(), true);
    if (key !== request() || !current()) return;
    const continuationFailed = failedPage(value);
    if (!continuationFailed) position(settled()).pages++;
    const page = value.error ? { ...previous, error: value.error } : value;
    result.mutate({ key, page, continuationFailed });
  });
  const refresh = () => result.refetch();
  const selectedKey = signal(position(initial).selected);
  const collapsed = signal(false);
  const pickedRow = () => data()?.rows.find((row) => rowKey(row) === selectedKey());
  const selected = () => collapsed() ? null : pickedRow();
  const toggleDetail = () => {
    if (pickedRow() && !searchOpen()) collapsed.update((value) => !value);
  };
  const choose = (key: string | null) => {
    position(settled()).selected = key;
    selectedKey.set(key);
    collapsed.set(false);
  };
  watch(settled, (value) => selectedKey.set(position(value).selected));
  const pick = (row: ForgeEntryView) => choose(rowKey(row));
  const close = () => choose(null);
  keymap.bind({
    [shortcuts.workbench]: toggleDetail,
    [shortcuts.closePane]: () => { if (selected() && !searchOpen()) close(); },
  });
  const detail = (row: ForgeEntryView) => (
    <Each of={[row]} key={rowKey}>
      {(entry) => <ForgeDetail row={entry()} kind={props.kind} onClose={close} />}
    </Each>
  );
  const hosts = () => [...new Set(data()?.repositories.map((repo) => repo.host) ?? [])];
  const pendingList = () => (!anyOnline() && anyConnecting())
    || (anyOnline() && result.loading() && !data()?.rows.length);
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
  const showList = () => anyOnline() && Boolean(data()?.rows.length);
  const title = () => listTitle[props.kind]();
  const refreshControl = () => <IconButton icon="refresh" label={t("forge.refresh")} testID="forge-refresh" tip
    disabled={!anyOnline() || result.loading()} onPress={refresh} />;
  return (
    <View class="relative h-full min-w-0 flex-1 flex-col bg-background" testID={`forge-page-${props.kind}`}>
      <MainTitleBar>
        <IconButton icon="arrow-left" label={t("chrome.back")} onPress={leaveForgePage} testID="forge-back" />
        <Txt weight="medium" lines={1} grow>{title()}</Txt>
        <If when={isNarrow()}>{refreshControl()}</If>
        <If when={pickedRow()}>
          <IconButton icon={collapsed() ? "workbench" : "workbench-on"} testID="forge-toggle-detail"
            label={collapsed() ? t("workbench.show") : t("workbench.hide")} selected={!collapsed()}
            tip={{ shortcut: shortcuts.workbench }} onPress={toggleDetail} />
        </If>
      </MainTitleBar>
      <View class="min-h-0 min-w-0 flex-1 flex-row">
        <View class="min-h-0 min-w-0 flex-1">
          <View class="min-w-0 flex-row flex-wrap items-center gap-1.5 px-4 pb-2 pt-4"
            classList={{ "px-7": !isNarrow() }}>
            <View class="min-w-[176px] flex-1 flex-row items-center rounded-lg border border-line-2 bg-raised px-2 py-1 focus-within:border-focus"
              classList={{ "w-full flex-auto": isNarrow() }}>
              <Icon name="search" size={14} tone="3" />
              <Input value={options().query} onChange={(query) => update({ query: query.slice(0, 200) })}
                placeholder={props.kind === "pullRequests" ? t("forge.searchPullRequests") : t("forge.searchIssues")}
                testID="forge-search" autoFocus={props.kind === "pullRequests" && !isNarrow()} onSubmit={() => { settle.cancel(); settled.set(options()); }} />
              <If when={options().query}>
                <IconButton icon="close" label={t("forge.clearSearch")} onPress={() => update({ query: "" })} size={24} />
              </If>
            </View>
            <ForgeSort kind={props.kind} value={options().sort} onSelect={(sort) => update({ sort })} />
            <ForgeFilters kind={props.kind} options={options()} repositories={data()?.repositories ?? []} onChange={update} />
            <ForgeViews kind={props.kind} options={options()} onApply={(value) => preferences[props.kind].options.set(value)} />
            <If when={props.kind === "pullRequests"}>
              <ForgeHost host={options().host ?? undefined} hosts={hosts()} onSelect={(host) => update({ host })} />
            </If>
            <If when={!isNarrow()}>{refreshControl()}</If>
          </View>
          <If when={pendingList()} else={
            <If when={showList()} else={<EmptyList kind={props.kind} state={state()} query={settled().query} failure={data()?.failures[0]?.reason}
              refresh={refresh} clearSearch={() => update({ query: "" })} showProjects={() => update({ excludedProjects: [] })} />}>
              <Scroll class="min-h-0 flex-1" contentClass="gap-0 px-4 pb-4" testID="forge-scroll"
                contentOffset={{ y: position(settled()).offset }}
                onScroll={(event) => { position(settled()).offset = Math.max(0, event.offset.y); }}>
                <If when={!retryMore() && (data()?.failures.length || data()?.error)}>
                  <View class="mx-1 my-2 gap-1 rounded-lg border border-line-1 bg-raised p-2.5" testID="forge-partial-error">
                    <Txt tone="warning" size="small">{t("forge.partialError")}</Txt>
                    <Each of={data()?.failures ?? []} key={(failure) => repositoryKey(failure.repository)}>
                      {(failure) => <Txt tone="3" size="small">{t("forge.repositoryFailure", { repository: failure().repository.name, reason: failedLabels[failure().reason]() })}</Txt>}
                    </Each>
                    <View class="flex-row gap-1">
                      <Button label={t("forge.retry")} testID="forge-retry" onPress={refresh} />
                      <If when={data()?.failures.some((failure) => needsSignIn(failure.reason))}>
                        <Button label={t("forge.signIn")} onPress={showSignIn} />
                      </If>
                    </View>
                  </View>
                </If>
                <If when={props.kind === "issues"}>
                  <View class="px-2.5 pb-1 pt-3"><Txt tone="3" weight="medium" size="small">{t("settings.sourceControl.github")}</Txt></View>
                </If>
                <Each of={data()?.rows ?? []} key={rowKey}>
                  {(row) => <Row row={row()} kind={props.kind} selected={selectedKey() === rowKey(row())} onSelect={() => pick(row())} />}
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
        <If when={isWide() ? selected() : null} else={
          <If when={isWide() ? null : selected()}>
            {(row) => <Sheet open label={row().title} onOpenChange={(open) => { if (!open) close(); }}>
              <View class="h-[500px] min-h-0">{detail(row())}</View>
            </Sheet>}
          </If>
        }>
          {(row) => <View class="h-full w-[38%] min-w-[320px] max-w-[500px] shrink-0 border-l border-line-1">
            {detail(row())}
          </View>}
        </If>
      </View>
    </View>
  );
}
