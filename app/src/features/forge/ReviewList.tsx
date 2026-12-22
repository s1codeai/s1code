import { computed, keymap, Scroll, signal, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { searchOpen } from "../../shared/dialogs";
import { pending } from "../../lib/timers";
import { environments } from "../../store/session";
import type { ForgeEntryView, ForgeListFailureReason, ForgeListKind, ForgeListView, ForgeRepositoryView, ReviewScope } from "../../store/types";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Input } from "../../ui/Input";
import { Pressable } from "../../ui/Pressable";
import { SkeletonBar, SkeletonIcon } from "../../ui/Skeleton";
import { Tip } from "../../ui/Tip";
import { VirtualRows } from "../../ui/VirtualRows";
import { LineMark, Txt } from "../../ui/Txt";
import { formatAge, joinDots, tn } from "../../i18n/format";
import { openAddProject } from "../newthread/actions";
import { openSourceControlSettings } from "../settings/SettingsView";
import { prState, pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { clearedFilter, FilterChips, FilterMenu } from "./Controls";
import { ForgeChecks } from "./ForgeChecks";
import { issueStateName, issueStatus } from "./IssueStatus";
import { repositoryOf, reviewEntryKey, reviewReference, rowEntry, type ReviewEntry } from "./targets";
import { PullRequestSpeedActions, usePullRequestSpeedActions } from "./PullRequestSpeedActions";
import { anyOnline, useForgeList, type ForgeList } from "./forgeList";
import { boundFilterText, emptyFilter, filterFor, filterKey, isFiltered, listedKinds, listOptions, machineLabel, repositoryKey, reviewFilter, type ReviewFilter } from "./preferences";
import { attentionLook, rowGroups, rowId, useHeldRow } from "./reviewRows";
import { rowOpen } from "./listState";

import { listFailure } from "./failures";
import { scrollbarTheme } from "../../ui/scrollbar";
import { fieldFocus, type Tone } from "../../ui/styles";

function Skeleton() {
  return (
    <View class="px-2 pt-3" testID="forge-loading">
      <Each of={[0, 1, 2, 3, 4]}>
        {() => <View class="h-[49px] flex-row items-start gap-2 px-2 pt-2">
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

const emptyScope: Record<ReviewScope, () => string> = {
  all: () => t("review.empty"), pullRequests: () => t("forge.noPullRequests"), issues: () => t("forge.noIssues"),
};

const emptyTitle: Record<EmptyKind, (scope: ReviewScope) => string> = {
  offline: () => t("failure.disconnected"),
  error: () => t("forge.error"),
  auth: () => t("forge.signIn"),
  projects: () => t("forge.noProjects"),
  trackers: () => t("forge.noTrackers"),
  hidden: () => t("forge.hiddenProjects"),
  results: () => t("forge.noResults"),
  filtered: () => t("forge.noFiltered"),
  empty: (scope) => emptyScope[scope](),
};

const emptyDetail: Record<EmptyKind, (scope: ReviewScope, query: string) => string | undefined> = {
  offline: () => undefined,
  error: () => undefined,
  auth: () => t("forge.signInDetail"),
  projects: () => t("forge.addProjectDetail"),
  trackers: () => t("forge.noTrackersDetail"),
  hidden: () => undefined,
  results: (_, query) => t("forge.noResultsDetail", { query }),
  filtered: () => t("forge.noFilteredDetail"),
  empty: () => t("review.emptyDetail"),
};

function showSignIn() {
  openSourceControlSettings();
}

function EmptyList(props: {
  scope: ReviewScope;
  state: EmptyKind;
  query: string;
  failure?: ForgeListView["failures"][number];
  refresh: () => void;
  clearSearch: () => void;
  clearFilters: () => void;
  showProjects: () => void;
}) {
  return (
    <View class="min-h-0 flex-1 items-center justify-center gap-2 px-4" testID={`forge-empty-${props.state}`}>
      <View class="mb-2 size-10 items-center justify-center rounded-(--radius-box) border border-line-1 bg-raised">
        <Icon name={props.state === "error" || props.state === "offline" ? "alert-circle" : "check-circle"} size={18} tone="3" />
      </View>
      <Txt size="heading" weight="semibold" shrink>{emptyTitle[props.state](props.scope)}</Txt>
      <If when={props.state === "error" && props.failure ? listFailure(props.failure) : emptyDetail[props.state](props.scope, props.query)}>
        {(detail) => <View class="max-w-[300px] items-center text-center"><Txt tone="3" lines={3} shrink>{detail()}</Txt></View>}
      </If>
      <View class="flex-row flex-wrap justify-center gap-1 pt-2">
        <If when={props.state === "projects"}>
          <Button label={t("new.addProject")} icon="plus" variant="outline" onPress={() => openAddProject()} />
        </If>
        <If when={props.state === "auth"}>
          <Button label={t("forge.signIn")} variant="outline" onPress={showSignIn} />
        </If>
        <If when={props.state === "hidden"}>
          <Button label={t("forge.allProjects")} variant="outline" onPress={props.showProjects} />
        </If>
        <If when={props.state === "filtered"}>
          <Button label={t("forge.clearFilters")} variant="outline" onPress={props.clearFilters} testID="forge-empty-clear" />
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

type RowStatus = { label: string; tone: Tone; checks: boolean };

function rowStatus(row: ForgeEntryView): RowStatus | undefined {
  const plain = (label: string, checks = false): RowStatus => ({ label, tone: "3", checks });
  if (row.attention) return { label: attentionLook[row.attention].label(), tone: attentionLook[row.attention].tone, checks: row.attention === "checksFailed" };
  if (!rowOpen(row)) return plain(row.issueState ? issueStateName(row.issueState) : prState({ state: row.pullRequestState ?? undefined, isDraft: false }));
  if (row.draft) return plain(t("pr.draft"));
  if (row.checks === "failing") return plain(t("pr.checksFailed"), true);
  if (row.checks === "pending") return plain(t("pr.checksRunning"), true);
  if (row.reviewDecision === "changesRequested") return plain(t("pr.changesRequested"));
  if (row.reviewDecision === "reviewRequired") return plain(t("pr.reviewRequired"));
  return row.reviewDecision === "approved" ? plain(t("pr.approved")) : undefined;
}

function rowDetails(row: ForgeEntryView) {
  const size = typeof row.additions === "number" && typeof row.deletions === "number" ? `+${row.additions} −${row.deletions}` : null;
  return joinDots([
    row.target.host === "github.com" ? row.target.repository : `${row.target.host}/${row.target.repository}`, row.headBranch, size, row.assignees.length ? row.assignees.join(", ") : null,
    row.commentCount ? tn("issue.commentCount", row.commentCount) : null, row.labels.length ? row.labels.join(", ") : null,
  ].flatMap((part) => part ?? []));
}

function Row(props: { row: ForgeEntryView; selected: boolean; many: boolean; onSelect: () => void;
  group: string; speed: ReturnType<typeof usePullRequestSpeedActions> }) {
  const glyph = () => {
    const state = props.row.pullRequestState;
    return state ? { icon: pullRequestIcon({ state }), tone: pullRequestTone({ state, isDraft: props.row.draft }) } : issueStatus(props.row.issueState);
  };
  const place = () => [props.many ? props.row.target.repository : null, machineLabel(props.row.target.envId)].flatMap((part) => part ?? []);
  const age = () => {
    const date = Date.parse(props.row.updatedAt ?? "");
    return Number.isFinite(date) ? formatAge(date, Date.now()) : "";
  };
  const status = computed(() => rowStatus(props.row));
  return (
    <View class="min-w-0 flex-row items-center rounded-(--radius-row) hover:bg-surface-2"
      classList={{ "bg-surface-3": props.selected }} testID="forge-row" onMouseMove={(event) => props.speed.move(props.row, event)}>
      <Pressable shape="fill" selected={props.selected} label={props.row.title} testID="forge-open-row" onPress={props.onSelect}>
        <View class="min-w-0 flex-1 flex-row items-start gap-2 px-2 py-1.5">
          <LineMark><Icon name={glyph().icon} size={16} tone={glyph().tone} /></LineMark>
          <View class="min-w-0 flex-1">
            <View class="min-w-0 flex-row items-center gap-2" tooltip={<Tip label={props.row.title} detail={rowDetails(props.row)} placement="right" maxWidth={440} />}>
              <Txt weight="medium" lines={1} grow>{props.row.title}</Txt>
              <Txt size="small" tone="3" tabular>{age()}</Txt>
            </View>
            <View class="min-w-0 flex-row items-center gap-1.5">
              <Txt size="small" tone="3" tabular>{t("pr.number", { number: props.row.target.number })}</Txt>
              <Txt size="small" tone="3" lines={1} shrink>{[props.row.author, ...place()].filter(Boolean).join("  ")}</Txt>
              <If when={status()}>
                {(value) => <If when={value().checks ? props.row.checks : undefined} else={<Txt size="small" tone={value().tone} lines={1} testID="forge-row-status">{value().label}</Txt>}>
                  {(checks) => <ForgeChecks row={props.row} status={checks()} text={value().label} tone={value().tone} onPress={props.onSelect} />}
                </If>}
              </If>
            </View>
          </View>
        </View>
      </Pressable>
      <PullRequestSpeedActions row={props.row} group={props.group} speed={props.speed} />
    </View>
  );
}

const needsSignIn = (reason: ForgeListFailureReason) => reason === "missingTool" || reason === "unauthenticated";
const anyConnecting = () => environments().some((env) => env.connection === "connecting");

const savedOffsets = new Map<string, number>();

function useSettledFilter(scope: () => ReviewScope) {
  const wanted = computed(() => filterFor(scope(), reviewFilter()));
  const settled = signal(wanted());
  const timer = pending();
  watch(wanted, (value) => {
    if (value.query === settled().query) settled.set(value);
    else timer.after(300, () => settled.set(value));
    return timer.cancel;
  });
  return { wanted, settled, settle: () => { timer.cancel(); settled.set(wanted()); } };
}

function distinct<T>(values: T[], key: (value: T) => string): T[] {
  return [...new Map(values.map((value) => [key(value), value])).values()];
}

function useReviewLists(scope: () => ReviewScope, filter: () => ReviewFilter) {
  const optionsOf = (kind: ForgeListKind) => computed(() => listedKinds(filter()).includes(kind) ? listOptions(kind, scope(), filter()) : null);
  const lists: ForgeList[] = [
    useForgeList("pullRequests", optionsOf("pullRequests")),
    useForgeList("issues", optionsOf("issues")),
  ];
  const shown = () => lists.filter(({ kind }) => (scope() === "all" || scope() === kind) && listedKinds(filter()).includes(kind));
  const pages = () => shown().flatMap((list) => list.data() ?? []);
  return {
    all: lists, shown, pages,
    rows: () => pages().map((page) => page.rows),
    repositories: computed(() => distinct(lists.flatMap((list) => list.data()?.repositories ?? []), repositoryKey)),
    failures: () => distinct(pages().flatMap((page) => page.failures), ({ repository }) => repositoryKey(repository)),
    error: (): ForgeListView["error"] => pages().find((page) => page.error)?.error ?? null,
    refresh: () => lists.forEach((list) => list.refresh()),
    reload: () => lists.forEach((list) => list.reload()),
    interacted: () => lists.forEach((list) => list.interacted()),
    loading: () => shown().some((list) => list.loading()),
    pending: () => shown().some((list) => list.pending()),
  };
}

export function ReviewList(props: {
  scope: ReviewScope;
  selected?: ReviewEntry;
  revision: number;
  onSelect: (entry: ReviewEntry) => void;
  onScope: (scope: ReviewScope) => void;
  onFirst: (first: ReviewEntry | undefined) => void;
  onRepositories: (repositories: ForgeRepositoryView[]) => void;
  onRows: (rows: ForgeEntryView[]) => void;
  onSpeedAction: () => void;
  onLink: (url: string) => boolean;
}) {
  const { wanted, settled, settle } = useSettledFilter(() => props.scope);
  const update = (patch: Partial<ReviewFilter>) => reviewFilter.update((old) => ({ ...filterFor(props.scope, old), ...patch }));
  const lists = useReviewLists(() => props.scope, settled);
  const view = computed(() => `${props.scope} ${filterKey(settled())}`);
  const selectedKey = computed(() => props.selected && reviewEntryKey(props.selected));
  const base = computed(() => rowGroups(lists.rows(), settled().sort === "newest"));
  const speed = usePullRequestSpeedActions(base, settled, (row) => rowId(row) === selectedKey(), () => {
    props.onSpeedAction();
    lists.refresh();
  });
  const overlaid = computed(() => base().map((group) => ({ ...group, rows: speed.visible(group.rows) })));
  const placed = useHeldRow(overlaid, selectedKey, view);
  const caughtUp = () => props.scope !== "issues" && placed()[0]?.key === "needsMe" && !placed()[0]?.rows.length && !isFiltered(settled()) && !lists.pending();
  const shown = computed(() => placed().filter((group) => group.rows.length || (group.key === "needsMe" && caughtUp())));
  const count = () => shown().reduce((total, group) => total + group.rows.length, 0);
  watch(lists.rows, (rows) => {
    const all = rows.flat();
    speed.reconcile(all);
    props.onRows(all);
  });
  watch(() => [lists.loading(), lists.repositories()] as const, ([loading, repositories]) => {
    if (!loading && lists.pages().length) props.onRepositories(repositories);
  });
  watch(() => anyOnline() && !lists.pending() && wanted() === settled() ? shown().find((group) => group.rows.length)?.rows[0] : undefined,
    (first) => props.onFirst(first && rowEntry(first)));
  let search: ViewRef | undefined;
  keymap.bind("mod+f", () => { if (!searchOpen()) search?.focus(); }, { when: "always", overFocused: true });
  const step = (direction: 1 | -1) => {
    const rows = shown().flatMap((group) => group.rows);
    const at = rows.findIndex((row) => rowId(row) === selectedKey());
    const next = rows[Math.max(0, Math.min(rows.length - 1, at + direction))];
    if (next && !searchOpen()) props.onSelect(rowEntry(next));
  };
  keymap.bind("down", () => step(1), { when: "notEditing" });
  keymap.bind("up", () => step(-1), { when: "notEditing" });
  const { revision } = props;
  watch(() => props.revision, (value) => { if (value !== revision) lists.refresh(); });
  const submit = () => {
    const query = wanted().query.trim();
    if (reviewReference(query) && props.onLink(query)) update({ query: "" });
    settle();
  };
  const many = computed(() => new Set(lists.repositories().map((repo) => repositoryOf({ host: repo.host, repository: repo.name }))).size > 1);
  const pendingList = () => (!anyOnline() && anyConnecting()) || (anyOnline() && lists.pending() && !count());
  const state = (): EmptyKind => {
    const pages = lists.pages();
    const failures = lists.failures();
    if (!anyOnline()) return "offline";
    if (!pages.length || lists.error()) return "error";
    if (failures.length) return failures.every((failure) => needsSignIn(failure.reason)) ? "auth" : "error";
    if (pages.every((page) => !page.projectCount)) return "projects";
    if (!lists.repositories().length) return "trackers";
    if (lists.repositories().every((repo) => settled().excludedProjects.includes(repositoryKey(repo)))) return "hidden";
    if (settled().query.trim()) return "results";
    return isFiltered(settled()) ? "filtered" : "empty";
  };
  const more = () => lists.shown().filter((list) => list.data()?.hasMore);
  const retryMore = () => lists.shown().some((list) => list.retryMore());
  const loadingMore = () => lists.shown().some((list) => list.loadingMore());
  const partial = () => !retryMore() && (lists.failures().length > 0 || lists.error() !== null);
  return (
    <View class="@container min-h-0 min-w-0 flex-1" testID={`forge-page-${props.scope}`}
      onKeyDown={(event) => { lists.interacted(); speed.onModifiers(event); }} onKeyUp={speed.onModifiers}
      onTouchStart={lists.interacted} onMouseMove={lists.interacted} onWheel={lists.interacted}>
      <View class="min-w-0 flex-row items-center gap-0.5 pb-1.5 pl-3 pr-2 pt-1.5">
        <View class={`h-[30px] min-w-0 flex-1 flex-row items-center gap-1.5 rounded-(--radius-row) border border-line-2 bg-raised pl-2 pr-1 ${fieldFocus}`}>
          <Icon name="search" size={14} tone="3" />
          <Input value={wanted().query} onChange={(query) => update({ query: boundFilterText(query) })} placeholder={t("review.search")} variant="line" small
            testID="forge-search" inputRef={(view) => { search = view; }} onSubmit={submit} />
          <If when={wanted().query}>
            <IconButton icon="close" label={t("forge.clearSearch")} onPress={() => update({ query: "" })} size={20} iconSize={14} />
          </If>
        </View>
        <FilterMenu scope={props.scope} filter={wanted()} rows={lists.rows().flat()} repositories={lists.repositories()} onChange={update}
          onApply={(saved) => { reviewFilter.set(saved.filter); props.onScope(saved.scope); }} />
        <IconButton icon="refresh" label={t("forge.refresh")} testID="forge-refresh" tip busy={anyOnline() && lists.loading()}
          disabled={!anyOnline()} onPress={lists.reload} />
      </View>
      <FilterChips filter={wanted()} repositories={lists.repositories()} onChange={update} />
      <If when={pendingList()} else={
        <If when={anyOnline() && count()} else={<EmptyList scope={props.scope} state={state()} query={settled().query} failure={lists.failures()[0]}
          refresh={lists.reload} clearSearch={() => update({ query: "" })} clearFilters={() => update({ ...clearedFilter, query: settled().query })}
          showProjects={() => update({ excludedProjects: emptyFilter.excludedProjects })} />}>
          <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 flex-1" contentClass="px-2 pb-4" testID="forge-scroll"
            onMouseUp={(event) => void speed.finish(event)} onMouseLeave={speed.leave}
            contentOffset={{ y: savedOffsets.get(view()) ?? 0 }}
            onScroll={(event) => { savedOffsets.set(view(), Math.max(0, event.offset.y)); }}>
            <If when={partial()}>
              <PartialFailure lists={lists} />
            </If>
            <Each of={shown()} key={(group) => group.key}>
              {(group) => <View testID={`forge-group-${group().key}`}>
                <If when={group().label} else={<View class="h-1" />}>
                  <View class="h-[34px] flex-row items-end gap-1.5 px-2 pb-1">
                    <Txt tone="3" weight="medium" size="small">{group().label}</Txt>
                    <If when={group().rows.length}><Txt tone="3" size="small" tabular>{group().rows.length}</Txt></If>
                  </View>
                </If>
                <If when={group().rows.length} else={<View class="h-7 justify-center px-2"><Txt size="small" tone="3" testID="forge-caught-up">{t("review.caughtUp")}</Txt></View>}>
                  <VirtualRows each={group().rows} keyExtractor={rowId} estimatedItemSize={49} gap={1}>
                    {(row) => <Row row={row()} group={group().key} speed={speed} many={many()}
                      selected={selectedKey() === rowId(row())} onSelect={() => props.onSelect(rowEntry(row()))} />}
                  </VirtualRows>
                </If>
              </View>}
            </Each>
            <If when={more().length}>
              <View class="items-center gap-1 pt-3">
                <If when={retryMore()}><Txt size="small" tone="warning">{t("forge.partialError")}</Txt></If>
                <Button size="small" label={retryMore() ? t("forge.retryMore") : t("forge.more")} variant="outline"
                  testID={retryMore() ? "forge-more-retry" : "forge-more"} busy={loadingMore()}
                  disabled={lists.loading() || loadingMore()} onPress={() => more().forEach((list) => list.loadMore())} />
              </View>
            </If>
          </Scroll>
        </If>
      }>
        <Skeleton />
      </If>
    </View>
  );
}

function PartialFailure(props: { lists: ReturnType<typeof useReviewLists> }) {
  const { lists } = props;
  const text = () => {
    const [first, ...rest] = lists.failures();
    if (!first || rest.length) return t("forge.partialError");
    return t("forge.repositoryFailure", { repository: first.repository.name, reason: listFailure(first) });
  };
  const details = () => lists.failures().map((failure) => t("forge.repositoryFailure", { repository: failure.repository.name, reason: listFailure(failure) })).join("\n");
  const signIn = () => lists.failures().some((failure) => needsSignIn(failure.reason));
  return <View class="mt-1.5 min-h-7 min-w-0 flex-row items-center gap-2 px-2" testID="forge-partial-error" tooltip={<Tip label={text()} detail={lists.failures().length > 1 ? details() : undefined} maxWidth={440} />}>
    <Icon name="alert-circle" size={14} tone="warning" />
    <Txt tone="2" size="small" lines={1} grow>{text()}</Txt>
    <If when={signIn()} else={<Button size="small" label={t("forge.retry")} testID="forge-retry" busy={lists.loading()} disabled={lists.loading()} onPress={lists.reload} />}>
      <Button size="small" label={t("forge.signIn")} onPress={showSignIn} />
    </If>
  </View>;
}
