import { Scroll, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { loadIssueCandidates } from "../../store/forge";
import type { ForgeListKind, ForgeListOptions, ForgeListSort, ForgeRepositoryView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Input } from "../../ui/Input";
import { TextField } from "../../ui/TextField";
import { ForgePopup } from "./ForgePopup";
import { ReviewPicker, type Candidate } from "./ReviewFields";
import { Menu, MenuItem, MenuNote, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { Txt } from "../../ui/Txt";
import { isNarrow } from "../../ui/layout";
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
    <Menu label={t("forge.sort")} width="narrow"
      trigger={<MenuTrigger variant="control" label={sortLabels[props.value]()} icon="arrow-down" testID="forge-sort" />}>
      <Each of={sorts[props.kind]} key={(value) => value}>
        {(value) => <MenuItem label={sortLabels[value()]()} checkable checked={props.value === value()}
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

function FilterField(props: { label: string; alignEnd?: boolean; children: JSX.Element }) {
  return (
    <>
      <Txt size="small" tone="2">{props.label}</Txt>
      <View class="min-w-0" classList={{ "items-end": props.alignEnd === true }}>
        {props.children}
      </View>
    </>
  );
}

function FilterSelect<T extends string>(props: {
  label: string;
  testID: string;
  value: T;
  options: T[];
  name: (value: T) => string;
  onSelect: (value: T) => void;
}) {
  return (
    <FilterField label={props.label} alignEnd>
      <Menu label={props.label} width="narrow" align="end"
        trigger={<MenuTrigger variant="control" label={props.name(props.value)} testID={props.testID} truncate />}>
        <Each of={props.options} key={(option) => option}>
          {(option) => <MenuItem label={props.name(option())} checkable checked={props.value === option()}
            onSelect={() => props.onSelect(option())} />}
        </Each>
      </Menu>
    </FilterField>
  );
}

function FilterInput(props: { label: string; value: string; testID: string; onChange: (value: string) => void }) {
  return (
    <FilterField label={props.label}>
      <View class="min-w-0 rounded-md border border-line-1 py-0.5">
        <Input value={props.value} placeholder={t("forge.any")} accessibilityLabel={props.label}
          testID={props.testID} onChange={(value) => props.onChange(boundFilterText(value))} />
      </View>
    </FilterField>
  );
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

export function ForgeFilters(props: {
  kind: ForgeListKind;
  options: ForgeListOptions;
  repositories: ForgeRepositoryView[];
  onChange: Update;
}) {
  const open = signal(false);
  const count = () => {
    const options = props.options;
    return [options.state !== "open", options.involvement !== "all",
      options.projectId || options.excludedProjects.length, options.draft != null,
      options.review, options.checks, options.author, options.assignee, options.labels.some(Boolean)].filter(Boolean).length;
  };
  const projectLabel = (key: string) => {
    const repository = props.repositories.find((repo) => repositoryKey(repo) === key);
    return repository ? repositoryLabel(repository) : t("forge.allProjects");
  };
  const issueRepositories = () => props.repositories.filter((repo) =>
    !props.options.excludedProjects.includes(repositoryKey(repo)) && (!props.options.host || repo.host === props.options.host));
  const draftFilter = () => {
    if (props.options.draft === undefined || props.options.draft === null) return "";
    return props.options.draft ? "only" : "hide";
  };
  return (
    <ForgePopup label={t("forge.filters")} icon="filter" testID="forge-filters"
      selected={count() > 0 || open()} open={open()} onOpenChange={open.set}
      trailing={<If when={count() > 0}><View class="rounded-full bg-surface-3 px-1.5"><Txt size="small" tabular>{count()}</Txt></View></If>}>
      <Scroll class="max-h-[420px] min-h-0" contentClass="gap-2 p-3" style={{ width: isNarrow() ? undefined : 300 }}>
        <View class="@container min-w-0">
          <View class="grid grid-cols-1 items-center gap-2 @[250px]:grid-cols-[max-content_minmax(0,1fr)]">
            <FilterSelect label={t("forge.state")} testID="forge-state" value={props.options.state}
              options={states[props.kind]} name={(value) => stateLabels[value]()} onSelect={(state) => props.onChange({ state })} />
            <FilterSelect label={t("forge.involvement")} testID="forge-involvement" value={props.options.involvement}
              options={involvements[props.kind]} name={(value) => involvementLabels[value]()}
              onSelect={(involvement) => props.onChange({ involvement })} />
            <If when={props.kind === "pullRequests"} else={
              <FilterField label={t("forge.projects")} alignEnd>
                <Menu label={t("forge.projects")} width="narrow" align="end"
                  trigger={<MenuTrigger variant="control" label={t("forge.projects")} testID="forge-project" truncate />}>
                  <MenuItem label={t("forge.allProjects")} onSelect={() => props.onChange({ excludedProjects: [] })} />
                  <Each of={props.repositories} key={repositoryKey}>
                    {(repo) => {
                      const id = () => repositoryKey(repo());
                      const included = () => !props.options.excludedProjects.includes(id());
                      return <MenuItem label={repositoryLabel(repo())} checkable checked={included()}
                        onSelect={() => props.onChange({ excludedProjects: included()
                          ? [...props.options.excludedProjects, id()]
                          : props.options.excludedProjects.filter((project) => project !== id()) })} />;
                    }}
                  </Each>
                </Menu>
              </FilterField>
            }>
              <FilterSelect label={t("forge.projects")} testID="forge-project" value={props.options.projectId ?? ""}
                options={["", ...props.repositories.map(repositoryKey)]} name={projectLabel}
                onSelect={(projectId) => props.onChange({ projectId: projectId || undefined })} />
              <FilterSelect label={t("forge.drafts")} testID="forge-draft"
                value={draftFilter()}
                options={["", "only", "hide"]} name={(value) => {
                  if (value === "only") return t("forge.onlyDrafts");
                  return value === "hide" ? t("forge.hideDrafts") : t("forge.any");
                }}
                onSelect={(value) => props.onChange({ draft: value ? value === "only" : undefined })} />
              <FilterSelect label={t("pr.reviews")} testID="forge-review" value={props.options.review ?? ""}
                options={Object.keys(reviewLabels)} name={(value) => reviewLabels[value]?.() ?? t("forge.any")}
                onSelect={(review) => props.onChange({ review: review || undefined })} />
              <FilterSelect label={t("pr.checks")} testID="forge-checks" value={props.options.checks ?? ""}
                options={Object.keys(checkLabels)} name={(value) => checkLabels[value]?.() ?? t("forge.any")}
                onSelect={(checks) => props.onChange({ checks: checks || undefined })} />
              <FilterInput label={t("forge.author")} value={props.options.author ?? ""} testID="forge-author"
                onChange={(author) => props.onChange({ author: author || undefined })} />
            </If>
            <If when={props.kind === "issues"} else={
              <FilterInput label={t("issue.labels")} value={props.options.labels.join(",")} testID="forge-label"
                onChange={(value) => props.onChange({ labels: value.split(",").slice(0, labelLimit).map(boundFilterText) })} />
            }>
              <FilterField label={t("issue.assignees")}>
                <ReviewPicker people label={t("issue.assignees")} values={props.options.assignee ? [props.options.assignee] : []}
                  allowed testID="forge-assignee" filter single load={(query) => issueFilterCandidates(issueRepositories(), query, "people")}
                  save={async ([assignee]) => { props.onChange({ assignee }); return true; }} />
              </FilterField>
              <FilterField label={t("issue.labels")}>
                <ReviewPicker label={t("issue.labels")} values={props.options.labels} allowed testID="forge-label" filter limit={20}
                  load={(query) => issueFilterCandidates(issueRepositories(), query, "labels")}
                  save={async (labels) => { props.onChange({ labels }); return true; }} />
              </FilterField>
            </If>
          </View>
        </View>
        <View class="flex-row justify-between gap-2">
          <Button label={t("forge.clearFilters")} onPress={() => {
            props.onChange({ ...defaults(props.kind), query: props.options.query, sort: props.options.sort,
              projectId: undefined, host: undefined, draft: undefined, review: undefined, checks: undefined,
              author: undefined, assignee: undefined });
            open.set(false);
          }} />
          <If when={isNarrow()}>
            <Button label={t("common.close")} variant="outline" testID="forge-close-filters" onPress={() => open.set(false)} />
          </If>
        </View>
      </Scroll>
    </ForgePopup>
  );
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
        trigger={<MenuTrigger variant="control" label={selected()?.name ?? t("forge.views")} icon="pin" testID="forge-views" />}>
        <If when={views()().length === 0}><MenuNote text={t("forge.noViews")} /></If>
        <Each of={views()()} key={(view) => view.id}>
          {(view) => <MenuItem label={view().name} testID="forge-saved-view" checkable checked={view().id === selected()?.id && !modified()}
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
