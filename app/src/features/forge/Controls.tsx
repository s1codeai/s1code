import { resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { loadIssueCandidates } from "../../store/forge";
import type { ForgeEntryView, ForgeListKind, ForgeListOptions, ForgeListSort, ForgeRepositoryView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Txt } from "../../ui/Txt";
import { Input } from "../../ui/Input";
import { TextField } from "../../ui/TextField";
import { type Candidate } from "./ReviewFields";
import { Menu, MenuItem, MenuNote, MenuSeparator, MenuTrigger, SubMenu } from "../../ui/Menu";
import type { IconName } from "../../ui/icons";
import { pending } from "../../lib/timers";
import { boundFilterText, defaults, involvements, labelLimit, preferences, repositoryKey, repositoryLabel, sorts, states, viewKey, type SavedView } from "./preferences";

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

type Update = (changes: Partial<ForgeListOptions>) => void;

export function ForgeSort(props: { kind: ForgeListKind; value: ForgeListSort; onSelect: (value: ForgeListSort) => void }) {
  return (
    <Menu label={t("forge.sort")} width="compact"
      trigger={<MenuTrigger variant="control" compactLabel={t("forge.sort")} label={sortLabels[props.value]()} icon="arrow-down" testID="forge-sort" />}>
      <Each of={sorts[props.kind]} key={(value) => value}>
        {(value) => <MenuItem compact label={sortLabels[value()]()} checkable checked={props.value === value()}
          onSelect={() => props.onSelect(value())} />}
      </Each>
    </Menu>
  );
}

export function ForgeHost(props: { host?: string; hosts: string[]; onSelect: (host?: string) => void }) {
  return (
    <Menu label={t("forge.host")} width="narrow" align="end"
      trigger={<MenuTrigger variant="control" label={props.host ?? t("forge.all")} icon="branch" testID="forge-host" />}>
      <MenuItem label={t("forge.all")} checkable checked={!props.host} onSelect={() => props.onSelect()} />
      <Each of={props.hosts} key={(host) => host}>
        {(host) => <MenuItem label={host()} checkable checked={host() === props.host} onSelect={() => props.onSelect(host())} />}
      </Each>
    </Menu>
  );
}

const stateIcons: Record<ForgeListOptions["state"], IconName> = {
  all: "filter", open: "pull-request", closed: "stop", merged: "merged",
};
const involvementIcons: Record<ForgeListOptions["involvement"], IconName> = {
  all: "subagents", authored: "rename", reviewing: "chat", assigned: "agent", mentioned: "chat",
};

function FilterSelect<T extends string>(props: {
  label: string; icon: IconName; testID: string; value: T; options: T[];
  name: (value: T) => string; optionIcon?: (value: T) => IconName;
  onSelect: (value: T) => void;
}) {
  return <SubMenu compact label={props.label} icon={props.icon} value={props.name(props.value)} testID={props.testID}>
    <Each of={props.options} key={(option) => option}>
      {(option) => <MenuItem compact label={props.name(option())} icon={props.optionIcon?.(option())}
        checkable checked={props.value === option()} onSelect={() => props.onSelect(option())} />}
    </Each>
  </SubMenu>;
}

function SearchFilter(props: {
  label: string; picked: string[]; choose: (values: string[]) => void; single?: boolean; limit?: number;
  candidates: Candidate[]; load?: (query: string) => Promise<{ values: Candidate[]; error?: unknown }>;
  loaded?: number; loadingLabel?: string; freeInput?: boolean; anyLabel?: string;
}) {
  const text = signal("");
  const query = signal("");
  const timer = pending();
  const remote = resource(() => props.load ? query() : null, (key) => props.load?.(key));
  const rows = () => {
    const needle = text().trim().toLowerCase();
    const available = remote()?.values ?? props.candidates;
    const merged = new Map([...props.picked.map((value): Candidate => ({ value })), ...available].map((candidate) => [candidate.value, candidate]));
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
    <MenuItem compact label={props.anyLabel ?? t("forge.any")} testID="forge-filter-any" checked={!props.picked.length}
      checkable closeOnSelect={props.single} onSelect={() => props.choose([])} />
    <Each of={rows().slice(0, 12)} key={(candidate) => candidate.value}>
      {(candidate) => <MenuItem compact label={candidate().value} description={candidate().detail}
        checkable={props.single ? true : "multiple"} checked={props.picked.includes(candidate().value)}
        closeOnSelect={props.single} onSelect={() => choose(candidate().value)} />}
    </Each>
    <If when={props.freeInput && typed() && !rows().some(({ value }) => value.toLowerCase() === typed().toLowerCase())}>
      <MenuItem compact label={t("forge.useFilter", { value: typed() })} closeOnSelect={props.single} onSelect={() => choose(typed())} />
    </If>
    <If when={remote.loading()}><MenuNote text={props.loadingLabel ?? t("forge.loadingFilters")} /></If>
    <If when={remote.error() || remote()?.error}>
      <MenuItem compact label={t("forge.retry")} closeOnSelect={false} onSelect={() => remote.refetch()} />
    </If>
    <If when={props.loaded !== undefined}><MenuNote text={t("forge.loadedFromRows", { count: props.loaded ?? 0 })} /></If>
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

async function issueFilterCandidates(
  repositories: ForgeRepositoryView[], query: string, field: "people" | "labels",
) {
  const replies = await Promise.all(repositories.map((repo) => loadIssueCandidates({
    envId: repo.envId, projectId: repo.projectId, host: repo.host, repository: repo.name, number: 1,
  }, query)));
  const values = new Map<string, Candidate>();
  for (const reply of replies) {
    const choices = field === "labels"
      ? reply.value?.labels.map((label) => ({ value: label.name, detail: label.description ?? undefined }))
      : reply.value?.people.map((person) => ({ value: person.login, detail: person.name ?? undefined }));
    for (const choice of choices ?? []) values.set(choice.value.toLowerCase(), choice);
  }
  return { values: [...values.values()].sort((a, b) => a.value.localeCompare(b.value)), error: replies.find((reply) => reply.error)?.error };
}

function MenuCount(props: { count: number }) {
  return <View class="rounded-full bg-surface-3 px-1.5"><Txt size="small" tabular>{props.count}</Txt></View>;
}

export function ForgeFilters(props: {
  kind: ForgeListKind;
  options: ForgeListOptions;
  repositories: ForgeRepositoryView[];
  rows: ForgeEntryView[];
  onChange: Update;
}) {
  const isPR = () => props.kind === "pullRequests";
  const count = () => {
    const options = props.options;
    return [options.state !== "open", options.involvement !== "all",
      options.projectId || options.excludedProjects.length, options.draft != null,
      options.review, options.checks, options.author, options.assignee, options.labels.some(Boolean)].filter(Boolean).length;
  };
  const groups = () => props.repositories.filter((repo) =>
    !props.options.excludedProjects.includes(repositoryKey(repo)) && (!props.options.host || repo.host === props.options.host));
  const projectOptions = () => props.repositories.map((repo) => ({ value: repositoryKey(repo), detail: repositoryLabel(repo) }));
  const projectValue = () => {
    const project = projectOptions().find(({ value }) => value === props.options.projectId);
    if (project) return project.detail;
    return props.options.excludedProjects.length ? t("forge.projectCount", { count: groups().length }) : t("forge.allProjects");
  };
  const draftOptions = { "": () => t("forge.any"), only: () => t("forge.onlyDrafts"), hide: () => t("forge.hideDrafts") };
  const draft = () => {
    if (props.options.draft == null) return "";
    return props.options.draft ? "only" : "hide";
  };
  const labels = () => [...new Set(props.rows.flatMap((row) => row.labels))].sort().map((value) => ({ value }));
  const authors = () => [...new Set(props.rows.flatMap((row) => row.author ? [row.author] : []))].sort().map((value) => ({ value }));
  const clear = () => props.onChange({
    ...defaults(props.kind), query: props.options.query, sort: props.options.sort, projectId: undefined,
    host: undefined, draft: undefined, review: undefined, checks: undefined, author: undefined, assignee: undefined,
  });
  return <Menu label={t("forge.filters")} width="narrow"
    trigger={<MenuTrigger variant="control" label={t("forge.filters")} icon="filter" testID="forge-filters"
      trailing={<If when={count() > 0}><MenuCount count={count()} /></If>} />}>
    <FilterSelect label={t("forge.state")} icon="pull-request" testID="forge-state" value={props.options.state}
      options={states[props.kind]} name={(state) => stateLabels[state]()} optionIcon={(state) => !isPR() && state === "open" ? "pending" : stateIcons[state]} onSelect={(state) => props.onChange({ state })} />
    <FilterSelect label={t("forge.involvement")} icon="agent" testID="forge-involvement" value={props.options.involvement}
      options={involvements[props.kind]} name={(value) => involvementLabels[value]()} optionIcon={(value) => involvementIcons[value]}
      onSelect={(involvement) => props.onChange({ involvement })} />
    <MenuSeparator />
    <If when={isPR()} else={
      <SubMenu compact label={t("issue.assignees")} icon="agent" value={props.options.assignee ?? t("forge.any")} testID="forge-assignee">
        <SearchFilter label={t("issue.assignees")} picked={props.options.assignee ? [props.options.assignee] : []}
          single candidates={[]} load={(query) => issueFilterCandidates(groups(), query, "people")}
          loadingLabel={t("forge.loadingPeople")} choose={([assignee]) => props.onChange({ assignee })} />
      </SubMenu>
    }>
      <SubMenu compact label={t("forge.author")} icon="rename" value={props.options.author ?? t("forge.everyone")} testID="forge-author">
        <SearchFilter label={t("forge.author")} picked={props.options.author ? [props.options.author] : []}
          single freeInput anyLabel={t("forge.everyone")} candidates={authors()} loaded={props.rows.length}
          choose={([author]) => props.onChange({ author })} />
      </SubMenu>
    </If>
    <SubMenu compact label={t("issue.labels")} icon="pin" value={props.options.labels.join(", ") || t("forge.any")} testID="forge-label">
      <SearchFilter label={t("issue.labels")} picked={props.options.labels} limit={isPR() ? labelLimit : 20}
        candidates={labels()} freeInput={isPR()} loaded={props.rows.length}
        load={isPR() ? undefined : (query) => issueFilterCandidates(groups(), query, "labels")}
        choose={(labels) => props.onChange({ labels })} />
    </SubMenu>
    <If when={isPR()}>
      <FilterSelect label={t("forge.drafts")} icon="file" testID="forge-draft" value={draft()} options={["", "only", "hide"]}
        name={(value) => draftOptions[value]()}
        onSelect={(value) => props.onChange({ draft: value ? value === "only" : undefined })} />
      <FilterSelect label={t("pr.reviews")} icon="chat" testID="forge-review" value={props.options.review ?? ""}
        options={Object.keys(reviewLabels)} name={(value) => reviewLabels[value]?.() ?? t("forge.any")}
        onSelect={(review) => props.onChange({ review: review || undefined })} />
      <FilterSelect label={t("pr.checks")} icon="check-circle" testID="forge-checks" value={props.options.checks ?? ""}
        options={Object.keys(checkLabels)} name={(value) => checkLabels[value]?.() ?? t("forge.any")}
        onSelect={(checks) => props.onChange({ checks: checks || undefined })} />
    </If>
    <MenuSeparator />
    <SubMenu compact label={t("forge.projects")} icon="folder" value={projectValue()} testID="forge-project">
      <ProjectFilter kind={props.kind} selected={props.options.projectId} excluded={props.options.excludedProjects}
        repositories={props.repositories} onChange={props.onChange} />
    </SubMenu>
    <MenuSeparator />
    <MenuItem compact label={t("forge.clearFilters")} icon="filter" onSelect={clear} />
  </Menu>;
}

function ProjectFilter(props: {
  kind: ForgeListKind; selected?: string | null; excluded: string[]; repositories: ForgeRepositoryView[]; onChange: Update;
}) {
  const query = signal("");
  const isPR = () => props.kind === "pullRequests";
  const repositories = () => props.repositories.filter((repo) => repositoryLabel(repo).toLowerCase().includes(query().trim().toLowerCase()));
  return <>
    <View class="px-1.5 py-1"><Input value={query()} onChange={query.set}
      placeholder={t("review.findCandidates", { label: t("forge.projects") })} /></View>
    <MenuItem compact icon="folder" label={t("forge.allProjects")} checkable
      checked={isPR() ? !props.selected : !props.excluded.length}
      onSelect={() => props.onChange({ projectId: undefined, excludedProjects: [] })} />
    <Each of={repositories().slice(0, 12)} key={repositoryKey}>
      {(repo) => {
        const id = () => repositoryKey(repo());
        const included = () => !props.excluded.includes(id());
        return <MenuItem compact icon="folder" label={repositoryLabel(repo())} checkable={isPR() ? true : "multiple"}
          checked={isPR() ? props.selected === id() : included()} closeOnSelect={isPR()}
          onSelect={() => props.onChange(isPR() ? { projectId: id() } : {
            excludedProjects: included() ? [...props.excluded, id()] : props.excluded.filter((project) => project !== id()),
          })} />;
      }}
    </Each>
  </>;
}

export function ForgeViews(props: {
  kind: ForgeListKind;
  options: ForgeListOptions;
  onApply: (options: ForgeListOptions) => void;
}) {
  const editing = signal<SavedView | "new" | null>(null);
  const name = signal("");
  const views = () => preferences[props.kind].views;
  const applied = signal<string | null>(null);
  const selected = () => views()().find((view) => view.id === applied())
    ?? views()().find((view) => viewKey(view.options) === viewKey(props.options));
  const modified = () => {
    const view = selected();
    return view !== undefined && viewKey(view.options) !== viewKey(props.options);
  };
  function start(view: SavedView | "new") {
    name.set(view === "new" ? "" : view.name);
    editing.set(view);
  }
  function save() {
    const target = editing();
    const title = name().trim().slice(0, 80);
    if (!target || !title) return;
    if (target === "new") {
      const id = String(Date.now());
      views().update((all) => [...all, { id, name: title, options: props.options }]);
      applied.set(id);
    } else {
      views().update((all) => all.map((view) => view.id === target.id ? { ...view, name: title } : view));
    }
    editing.set(null);
  }
  return (
    <>
      <Menu label={t("forge.views")} align="end"
        trigger={<MenuTrigger variant="control" label={selected() ? `${selected()?.name}${modified() ? " *" : ""}` : t("forge.views")} truncate icon="pin" testID="forge-views" />}>
        <If when={views()().length === 0}><MenuNote text={t("forge.noViews")} /></If>
        <Each of={views()()} key={(view) => view.id}>
          {(view) => <MenuItem icon="pin" label={view().name} testID="forge-saved-view" checkable checked={view().id === selected()?.id && !modified()}
            onSelect={() => { applied.set(view().id); props.onApply(view().options); }} />}
        </Each>
        <MenuSeparator />
        <MenuItem label={t("forge.saveView")} icon="plus" onSelect={() => start("new")} />
        <If when={selected()}>
          {(view) => <>
            <If when={modified()}>
              <MenuItem label={t("forge.updateView")} icon="check" onSelect={() => views().update((all) =>
                all.map((entry) => entry.id === view().id ? { ...entry, options: props.options } : entry))} />
            </If>
            <MenuItem label={t("forge.renameView")} icon="rename" onSelect={() => start(view())} />
            <MenuItem label={t("forge.deleteView")} icon="trash"
              onSelect={() => {
                const id = view().id;
                views().update((all) => all.filter((entry) => entry.id !== id));
                applied.set(null);
              }} />
          </>}
        </If>
      </Menu>
      <Dialog open={editing() !== null} title={editing() === "new" ? t("forge.saveView") : t("forge.renameView")}
        onOpenChange={(value) => { if (!value) editing.set(null); }}
        dismissLabel={t("common.cancel")} size="small" testID="forge-view-dialog" onSubmit={save}
        actions={<Button label={t("forge.save")} variant="solid" keys="enter" disabled={!name().trim()} onPress={save} testID="forge-save-view" />}>
        <View class="min-w-0 flex-row">
          <TextField value={name()} label={t("forge.viewName")} placeholder={t("forge.viewName")} width="full" autoFocus submitOnly
            onEdit={name.set} onCommit={save} testID="forge-view-name" />
        </View>
      </Dialog>
    </>
  );
}
