import { computed, resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { offerUndo } from "../../shared/notices";
import { loadFilterCandidates } from "../../store/forge";
import type { ForgeEntryView, ForgeFilterKind, ForgeListOptions, ForgeListSort, ForgeRepositoryView, ReviewScope } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Txt } from "../../ui/Txt";
import { Input } from "../../ui/Input";
import { TextField } from "../../ui/TextField";
import { labelCandidate, LabelDot, type Candidate } from "./ReviewFields";
import { ChoiceItem, Menu, MenuIconTrigger, MenuItem, MenuList, MenuNote, MenuSeparator, SubMenu } from "../../ui/Menu";
import { pending } from "../../lib/timers";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { boundFilterText, emptyFilter, filterKey, involvements, isFiltered, labelLimit, repositoryKey, repositoryLabel, reviewViews, sorts, states, updateReviewViews, type ReviewFilter, type SavedView } from "./preferences";

const stateLabels: Record<ForgeListOptions["state"], () => string> = {
  all: () => t("forge.all"),
  open: () => t("pr.open"),
  closed: () => t("pr.closed"),
  merged: () => t("pr.merged"),
};

const involvementLabels: Record<ForgeListOptions["involvement"], () => string> = {
  all: () => t("forge.everyone"),
  authored: () => t("forge.authored"),
  reviewing: () => t("forge.reviewing"),
  assigned: () => t("forge.assigned"),
  mentioned: () => t("forge.mentioned"),
};

const sortLabels: Record<ForgeListSort, () => string> = {
  ready: () => t("forge.ready"),
  blocked: () => t("forge.blocked"),
  updated: () => t("forge.updated"),
  newest: () => t("forge.newest"),
  oldest: () => t("forge.oldest"),
  largest: () => t("forge.largest"),
  smallest: () => t("forge.smallest"),
};

type Update = (changes: Partial<ReviewFilter>) => void;

function FilterSelect<T extends string>(props: {
  label: string; testID: string; value: T; options: T[];
  name: (value: T) => string;
  onSelect: (value: T) => void;
}) {
  return <SubMenu icon={null} label={props.label} value={props.name(props.value)} values={props.options.map(props.name)} testID={props.testID}>
    <Each of={props.options} key={(option) => option}>
      {(option) => <ChoiceItem compact label={props.name(option())} checked={props.value === option()} onSelect={() => props.onSelect(option())} />}
    </Each>
  </SubMenu>;
}

function SearchFilter(props: {
  label: string; picked: string[]; choose: (values: string[]) => void; single?: boolean; limit?: number;
  candidates: Candidate[]; load: (query: string) => Promise<{ values: Candidate[]; error?: unknown }>;
  loaded?: number; loadingLabel?: string; freeInput?: boolean; anyLabel?: string;
}) {
  const text = signal("");
  const query = signal("");
  const timer = pending();
  const remote = resource(query, (key) => props.load(key));
  const failed = () => Boolean(remote.error() || remote()?.error);
  const rows = () => {
    const needle = text().trim().toLowerCase();
    const hosted = remote()?.values ?? [];
    const merged = new Map<string, Candidate>(props.picked.map((value) => [value.toLowerCase(), { value }]));
    for (const candidate of [...props.candidates, ...hosted]) {
      const key = candidate.value.toLowerCase();
      const prior = merged.get(key);
      merged.set(key, { ...candidate, ...prior, labelColor: prior?.labelColor ?? candidate.labelColor });
    }
    return [...merged.values()].filter(({ value, detail }) => value.toLowerCase().includes(needle) || detail?.toLowerCase().includes(needle));
  };
  const choose = (value: string) => {
    if (props.single) props.choose([value]);
    else if (props.picked.includes(value)) props.choose(props.picked.filter((item) => item !== value));
    else if (props.picked.length < (props.limit ?? Infinity)) props.choose([...props.picked, value]);
  };
  const typed = () => boundFilterText(text().trim());
  return <>
    <View class="px-1.5 py-1">
      <Input value={text()} placeholder={t("review.findCandidates", { label: props.label })}
        accessibilityLabel={props.label} testID="forge-filter-query" onChange={(value) => {
          text.set(value);
          timer.after(250, () => query.set(value.trim()));
        }} onSubmit={() => { if (props.freeInput && typed()) choose(typed()); }} />
    </View>
    <MenuList waiting={remote() === undefined && !failed()} label={props.loadingLabel ?? t("forge.loadingFilters")} testID="forge-filter-choices">
      <ChoiceItem compact label={props.anyLabel ?? t("forge.any")} testID="forge-filter-any" checked={!props.picked.length} closeOnSelect={props.single === true} onSelect={() => props.choose([])} />
      <Each of={rows().slice(0, 50)} key={(candidate) => candidate.value}>
        {(candidate) => <ChoiceItem compact label={candidate().value} description={candidate().detail}
          leading={candidate().labelColor ? <LabelDot color={candidate().labelColor} /> : undefined}
          trailing={candidate().count ? <MenuCount count={candidate().count ?? 0} /> : undefined}
          many={!props.single} checked={props.picked.includes(candidate().value)} onSelect={() => choose(candidate().value)} />}
      </Each>
      <If when={props.freeInput && typed() && !rows().some(({ value }) => value.toLowerCase() === typed().toLowerCase())}>
        <ChoiceItem label={t("forge.useFilter", { value: typed() })} closeOnSelect={props.single === true} onSelect={() => choose(typed())} />
      </If>
      <If when={failed()}>
        <ChoiceItem label={t("forge.retry")} busy={remote.loading()} closeOnSelect={false} onSelect={() => remote.refetch()} />
      </If>
    </MenuList>
    <If when={props.loaded !== undefined}><MenuNote text={tn("forge.loadedFromRows", props.loaded ?? 0)} /></If>
  </>;
}

const reviewLabels: Record<string, () => string> = {
  "": () => t("forge.any"),
  approved: () => t("pr.approved"),
  changes_requested: () => t("pr.changesRequested"),
  required: () => t("forge.reviewRequired"),
  none: () => t("pr.noReviews"),
};

const checkLabels: Record<string, () => string> = {
  "": () => t("forge.any"),
  success: () => t("pr.passing"),
  failure: () => t("pr.failing"),
};

async function filterCandidates(repositories: ForgeRepositoryView[], kind: ForgeFilterKind, query: string) {
  const reply = await loadFilterCandidates(repositories, kind, query);
  const values = kind === "labels"
    ? reply.value?.labels.map(labelCandidate)
    : reply.value?.people.map((person) => ({ value: person.login, detail: person.name ?? undefined }));
  return { values: values ?? [], error: reply.error };
}

function loadedCandidates(rows: ForgeEntryView[], field: "labels" | "authors") {
  const candidates = new Map<string, Candidate>();
  for (const row of rows) {
    const values = field === "labels" ? row.labels : [row.author];
    for (const value of values) {
      if (!value) continue;
      const key = value.toLowerCase();
      const found = candidates.get(key);
      const color = field === "labels" ? row.labelColors.find((label) => label.name === value)?.color : undefined;
      candidates.set(key, { value: found?.value ?? value, labelColor: found?.labelColor ?? color, count: (found?.count ?? 0) + 1 });
    }
  }
  return [...candidates.values()].sort((a, b) => (b.count ?? 0) - (a.count ?? 0) || a.value.localeCompare(b.value));
}

function MenuCount(props: { count: number }) {
  return <View class="rounded-full bg-surface-3 px-1.5"><Txt size="small" tabular>{props.count}</Txt></View>;
}

const draftLabels = { "": () => t("forge.any"), only: () => t("forge.onlyDrafts"), hide: () => t("forge.hideDrafts") };
type DraftChoice = keyof typeof draftLabels;
function draftChoice(draft: ReviewFilter["draft"]): DraftChoice {
  if (draft == null) return "";
  return draft ? "only" : "hide";
}

function shownRepositories(filter: ReviewFilter, repositories: ForgeRepositoryView[]) {
  const excluded = new Set(filter.excludedProjects);
  return repositories.filter((repo) => {
    const key = repositoryKey(repo);
    return (!filter.projectId || filter.projectId === key) && !excluded.has(key) && (!filter.host || repo.host === filter.host);
  });
}

function projectsLabel(filter: ReviewFilter, repositories: ForgeRepositoryView[]) {
  const shown = shownRepositories({ ...filter, host: undefined }, repositories);
  const [only] = shown;
  if (only && shown.length === 1 && repositories.length > 1) return repositoryLabel(only);
  return filter.projectId || filter.excludedProjects.length ? t("forge.projectCount", { count: shown.length }) : t("forge.allProjects");
}

type Choice = { id: string; label: string; clear: Partial<ReviewFilter> };

function activeChoices(filter: ReviewFilter, repositories: ForgeRepositoryView[]): Choice[] {
  const choices: (Choice | false | null | undefined | "")[] = [
    filter.state !== "open" && { id: "state", label: filter.state === "all" ? t("review.everyState") : stateLabels[filter.state](), clear: { state: "open" } },
    filter.involvement !== "all" && { id: "involvement", label: involvementLabels[filter.involvement](), clear: { involvement: "all" } },
    filter.author && { id: "author", label: t("review.filterBy", { label: t("forge.author"), value: filter.author }), clear: { author: undefined } },
    filter.assignee && { id: "assignee", label: t("review.filterBy", { label: t("issue.assignees"), value: filter.assignee }), clear: { assignee: undefined } },
    filter.draft != null && { id: "draft", label: draftLabels[draftChoice(filter.draft)](), clear: { draft: undefined } },
    filter.review && { id: "review", label: reviewLabels[filter.review]?.() ?? filter.review, clear: { review: undefined } },
    filter.checks && { id: "checks", label: t("forge.checkSummary", { state: checkLabels[filter.checks]?.() ?? filter.checks }), clear: { checks: undefined } },
    (filter.projectId || filter.excludedProjects.length > 0) && { id: "projects", label: projectsLabel(filter, repositories), clear: { projectId: undefined, excludedProjects: [] } },
    filter.host && { id: "host", label: filter.host, clear: { host: undefined } },
    ...filter.labels.map((name) => ({ id: `label-${name}`, label: name, clear: { labels: filter.labels.filter((label) => label !== name) } })),
  ];
  return choices.filter((choice): choice is Choice => Boolean(choice));
}

export function FilterChips(props: { filter: ReviewFilter; repositories: ForgeRepositoryView[]; onChange: Update }) {
  const choices = computed(() => activeChoices(props.filter, props.repositories));
  return <If when={choices().length}>
    <View class="flex-row flex-wrap gap-1 px-3 pb-1.5" testID="forge-chips">
      <Each of={choices()} key={(choice) => choice.id}>
        {(choice) => <Pressable shape="filter" label={t("review.removeFilter", { label: choice().label })} testID={`forge-chip-${choice().id}`}
          onPress={() => props.onChange(choice().clear)}>
          <Txt size="small" tone="2" hoverTone="1" lines={1} shrink>{choice().label}</Txt>
          <Icon name="close" size={12} tone="3" hoverTone="1" />
        </Pressable>}
      </Each>
    </View>
  </If>;
}

export function FilterMenu(props: {
  scope: ReviewScope; filter: ReviewFilter; repositories: ForgeRepositoryView[]; rows: ForgeEntryView[];
  onChange: Update; onApply: (view: SavedView) => void;
}) {
  const groups = computed(() => shownRepositories(props.filter, props.repositories));
  const hosts = () => [...new Set(props.repositories.map((repo) => repo.host))];
  const labels = computed(() => loadedCandidates(props.rows, "labels"));
  const authors = computed(() => loadedCandidates(props.rows, "authors"));
  const views = useViews(props);
  return <>
    <Menu label={t("forge.filters")} align="end"
      trigger={<MenuIconTrigger icon="filter" label={t("review.filterAndSort")} active={isFiltered(props.filter)} testID="forge-filters" />}>
      <FilterSelect label={t("forge.state")} testID="forge-state" value={props.filter.state}
        options={states[props.scope]} name={(state) => stateLabels[state]()} onSelect={(state) => props.onChange({ state })} />
      <FilterSelect label={t("forge.involvement")} testID="forge-involvement" value={props.filter.involvement}
        options={involvements[props.scope]} name={(value) => involvementLabels[value]()}
        onSelect={(involvement) => props.onChange({ involvement })} />
      <FilterSelect label={t("forge.sort")} testID="forge-sort" value={props.filter.sort}
        options={sorts[props.scope]} name={(value) => sortLabels[value]()} onSelect={(sort) => props.onChange({ sort })} />
      <MenuSeparator />
      <SubMenu wide icon={null} label={t("forge.author")} value={props.filter.author ?? t("forge.everyone")} values={[t("forge.everyone")]} testID="forge-author">
        <SearchFilter label={t("forge.author")} picked={props.filter.author ? [props.filter.author] : []}
          single freeInput anyLabel={t("forge.everyone")} candidates={authors()} loaded={props.rows.length}
          loadingLabel={t("forge.loadingPeople")} load={(query) => filterCandidates(groups(), "authors", query)}
          choose={([author]) => props.onChange({ author })} />
      </SubMenu>
      <SubMenu wide icon={null} label={t("issue.assignees")} value={props.filter.assignee ?? t("forge.any")} values={[t("forge.any")]} testID="forge-assignee">
        <SearchFilter label={t("issue.assignees")} picked={props.filter.assignee ? [props.filter.assignee] : []}
          single candidates={[]} load={(query) => filterCandidates(groups(), "assignees", query)}
          loadingLabel={t("forge.loadingPeople")} choose={([assignee]) => props.onChange({ assignee })} />
      </SubMenu>
      <SubMenu wide icon={null} label={t("issue.labels")} value={props.filter.labels.join(", ") || t("forge.any")} values={[t("forge.any")]} testID="forge-label">
        <SearchFilter label={t("issue.labels")} picked={props.filter.labels} limit={labelLimit}
          candidates={labels()} freeInput loaded={props.rows.length}
          loadingLabel={t("review.loadingLabels")} load={(query) => filterCandidates(groups(), "labels", query)}
          choose={(labels) => props.onChange({ labels })} />
      </SubMenu>
      <If when={props.scope !== "issues"}>
        <FilterSelect label={t("forge.drafts")} testID="forge-draft" value={draftChoice(props.filter.draft)} options={Object.keys(draftLabels) as DraftChoice[]}
          name={(value) => draftLabels[value]()} onSelect={(value) => props.onChange({ draft: value ? value === "only" : undefined })} />
        <FilterSelect label={t("pr.reviews")} testID="forge-review" value={props.filter.review ?? ""}
          options={Object.keys(reviewLabels)} name={(value) => reviewLabels[value]?.() ?? t("forge.any")}
          onSelect={(review) => props.onChange({ review: review || undefined })} />
        <FilterSelect label={t("pr.checks")} testID="forge-checks" value={props.filter.checks ?? ""}
          options={Object.keys(checkLabels)} name={(value) => checkLabels[value]?.() ?? t("forge.any")}
          onSelect={(checks) => props.onChange({ checks: checks || undefined })} />
      </If>
      <MenuSeparator />
      <SubMenu wide icon={null} label={t("forge.projects")} value={projectsLabel(props.filter, props.repositories)}
        values={[t("forge.allProjects"), t("forge.projectCount", { count: props.repositories.length })]} testID="forge-project">
        <ProjectFilter filter={props.filter} repositories={props.repositories} onChange={props.onChange} />
      </SubMenu>
      <If when={hosts().length > 1}>
        <SubMenu icon={null} label={t("forge.host")} value={props.filter.host ?? t("forge.all")} values={[t("forge.all"), ...hosts()]} testID="forge-host">
          <ChoiceItem label={t("forge.all")} checked={!props.filter.host} onSelect={() => props.onChange({ host: undefined })} />
          <Each of={hosts()} key={(host) => host}>
            {(host) => <ChoiceItem label={host()} checked={host() === props.filter.host} onSelect={() => props.onChange({ host: host() })} />}
          </Each>
        </SubMenu>
      </If>
      <SubMenu icon={null} label={t("forge.views")} value={views.current()} testID="forge-views">{views.items()}</SubMenu>
      <If when={isFiltered(props.filter)}>
        <MenuSeparator />
        <ChoiceItem label={t("forge.clearFilters")} testID="forge-clear-filters"
          onSelect={() => props.onChange({ ...clearedFilter, query: props.filter.query, sort: props.filter.sort })} />
      </If>
    </Menu>
    {views.dialog()}
  </>;
}

export const clearedFilter: ReviewFilter = {
  ...emptyFilter, projectId: undefined, host: undefined, draft: undefined, review: undefined, checks: undefined, author: undefined, assignee: undefined,
};

function ProjectFilter(props: { filter: ReviewFilter; repositories: ForgeRepositoryView[]; onChange: Update }) {
  const query = signal("");
  const included = (id: string) => props.filter.projectId ? props.filter.projectId === id : !props.filter.excludedProjects.includes(id);
  const matches = computed(() => {
    const needle = query().trim().toLowerCase();
    return props.repositories.filter((repo) => !needle || repositoryLabel(repo).toLowerCase().includes(needle)).slice(0, 12);
  });
  const toggle = (id: string) => {
    const left = props.repositories.map(repositoryKey).filter((key) => (key === id) !== included(key));
    const known = new Set(props.repositories.map(repositoryKey));
    props.onChange({ projectId: undefined, excludedProjects: [
      ...props.filter.excludedProjects.filter((key) => !known.has(key)), ...[...known].filter((key) => !left.includes(key)),
    ] });
  };
  return <>
    <View class="px-1.5 py-1"><Input value={query()} onChange={query.set}
      placeholder={t("review.findCandidates", { label: t("forge.projects") })} /></View>
    <ChoiceItem compact label={t("forge.allProjects")} checked={!props.filter.projectId && !props.filter.excludedProjects.length}
      onSelect={() => props.onChange({ projectId: undefined, excludedProjects: [] })} />
    <Each of={matches()} key={repositoryKey}>
      {(repo) => <ChoiceItem compact label={repositoryLabel(repo())} many
        checked={included(repositoryKey(repo()))} onSelect={() => toggle(repositoryKey(repo()))} />}
    </Each>
  </>;
}

function useViews(props: { scope: ReviewScope; filter: ReviewFilter; onApply: (view: SavedView) => void }) {
  const editing = signal<SavedView | "new" | null>(null);
  const name = signal("");
  const applied = signal<string | null>(null);
  const matches = (view: SavedView) => view.scope === props.scope && filterKey(view.filter) === filterKey(props.filter);
  const selected = () => reviewViews().find((view) => view.id === applied()) ?? reviewViews().find(matches);
  const modified = () => {
    const view = selected();
    return view !== undefined && !matches(view);
  };
  const start = (view: SavedView | "new") => {
    name.set(view === "new" ? "" : view.name);
    editing.set(view);
  };
  const save = () => {
    const target = editing();
    const title = name().trim().slice(0, 80);
    if (!target || !title) return;
    if (target === "new") {
      const id = String(Date.now());
      updateReviewViews((all) => [...all, { id, name: title, scope: props.scope, filter: props.filter }]);
      applied.set(id);
    } else updateReviewViews((all) => all.map((view) => view.id === target.id ? { ...view, name: title } : view));
    editing.set(null);
  };
  return {
    current: () => {
      const view = selected();
      return view ? `${view.name}${modified() ? " *" : ""}` : undefined;
    },
    items: () => <>
      <If when={!reviewViews().length}><MenuNote text={t("forge.noViews")} /></If>
      <Each of={reviewViews()} key={(view) => view.id}>
        {(view) => <ChoiceItem label={view().name} testID="forge-saved-view" checked={view().id === selected()?.id && !modified()}
          onSelect={() => { applied.set(view().id); props.onApply(view()); }} />}
      </Each>
      <MenuSeparator />
      <MenuItem asks label={t("forge.saveView")} icon="plus" onSelect={() => start("new")} />
      <If when={selected()}>
        {(view) => <>
          <If when={modified()}>
            <MenuItem label={t("forge.updateView")} icon="check" onSelect={() => updateReviewViews((all) =>
              all.map((entry) => entry.id === view().id ? { ...entry, scope: props.scope, filter: props.filter } : entry))} />
          </If>
          <MenuItem asks label={t("forge.renameView")} icon="rename" onSelect={() => start(view())} />
          <MenuItem label={t("forge.deleteView")} icon="trash" destructive onSelect={() => {
            const removed = view();
            const place = reviewViews().indexOf(removed);
            updateReviewViews((all) => all.filter((entry) => entry.id !== removed.id));
            applied.set(null);
            offerUndo({
              key: "view",
              icon: "trash",
              text: (count) => count > 1 ? t("notice.view.many", { count }) : t("notice.view.one", { title: removed.name }),
              undo: () => updateReviewViews((all) => [...all.slice(0, place), removed, ...all.slice(place)]),
            });
          }} />
        </>}
      </If>
    </>,
    dialog: () => <Dialog open={editing() !== null} title={editing() === "new" ? t("forge.saveView") : t("forge.renameView")}
      onOpenChange={(value) => { if (!value) editing.set(null); }}
      dismissLabel={t("common.cancel")} size="small" testID="forge-view-dialog" onSubmit={save}
      actions={<Button label={t("forge.save")} variant="solid" keys="enter" disabled={!name().trim()} onPress={save} testID="forge-save-view" />}>
      <View class="min-w-0 flex-row">
        <TextField value={name()} label={t("forge.viewName")} placeholder={t("forge.viewName")} width="full" autoFocus submitOnly
          onEdit={name.set} onCommit={save} testID="forge-view-name" />
      </View>
    </Dialog>,
  };
}
