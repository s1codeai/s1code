import { Scroll, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import type { ForgeListKind, ForgeListOptions, ForgeListSort, ForgeRepositoryView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog, DialogField } from "../../ui/Dialog";
import { Input } from "../../ui/Input";
import { TextField } from "../../ui/TextField";
import { Menu, MenuItem, MenuNote, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { Popover } from "../../ui/Popover";
import { Sheet } from "../../ui/Sheet";
import { Txt } from "../../ui/Txt";
import type { IconName } from "../../ui/icons";
import { isNarrow } from "../../ui/layout";
import { defaults, involvements, preferences, sorts, states, viewKey, type SavedView } from "./preferences";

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
    <Menu label={t("forge.sort")} testID="forge-sort" width="narrow"
      trigger={<MenuTrigger variant="control" label={t("forge.sort")} icon="arrow-down" testID="forge-sort" />}>
      <Each of={sorts[props.kind]} key={(value) => value}>
        {(value) => <MenuItem label={sortLabels[value()]()} checkable checked={props.value === value()}
          onSelect={() => props.onSelect(value())} />}
      </Each>
    </Menu>
  );
}

export function ForgeHost(props: { host?: string; hosts: string[]; onSelect: (host?: string) => void }) {
  return (
    <Menu label={t("forge.host")} testID="forge-host" width="narrow" align="end"
      trigger={<MenuTrigger variant="control" label={props.host ?? t("forge.all")} icon="branch" testID="forge-host" />}>
      <MenuItem label={t("forge.all")} checkable checked={!props.host} onSelect={() => props.onSelect()} />
      <Each of={props.hosts} key={(host) => host}>
        {(host) => <MenuItem label={host()} checkable checked={host() === props.host} onSelect={() => props.onSelect(host())} />}
      </Each>
    </Menu>
  );
}

export function ForgePopup(props: {
  label: string;
  icon: IconName;
  testID: string;
  iconOnly?: boolean;
  children: JSX.Element;
  open: boolean;
  selected?: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const trigger = (press?: () => void) => <Button
    label={props.iconOnly ? "" : props.label} accessibilityLabel={props.label}
    icon={props.icon} variant={props.iconOnly ? "ghost" : "outline"}
    selected={props.selected ?? props.open} testID={props.testID} onPress={press} />;
  return <If when={isNarrow()} else={
    <Popover open={props.open} trigger={trigger()} align="end" onOpenChange={props.onOpenChange}>
      {props.children}
    </Popover>
  }>
    {trigger(() => props.onOpenChange(true))}
    <Sheet open={props.open} label={props.label} onOpenChange={props.onOpenChange}>
      {props.children}
    </Sheet>
  </If>;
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
    <View class="min-w-0 flex-row items-center justify-between gap-2">
      <Txt size="small" tone="2">{props.label}</Txt>
      <Menu label={props.label} testID={props.testID} width="narrow" align="end"
        trigger={<MenuTrigger variant="control" label={props.name(props.value)} testID={props.testID} />}>
        <Each of={props.options} key={(option) => option}>
          {(option) => <MenuItem label={props.name(option())} checkable checked={props.value === option()}
            onSelect={() => props.onSelect(option())} />}
        </Each>
      </Menu>
    </View>
  );
}

function FilterInput(props: { label: string; value: string; testID: string; onChange: (value: string) => void }) {
  return (
    <View class="min-w-0 flex-row items-center justify-between gap-2">
      <Txt size="small" tone="2">{props.label}</Txt>
      <View class="min-w-0 flex-1 rounded-md border border-line-1 py-0.5">
        <Input value={props.value} placeholder={t("forge.any")} accessibilityLabel={props.label}
          testID={props.testID} onChange={props.onChange} />
      </View>
    </View>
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

export function ForgeFilters(props: {
  kind: ForgeListKind;
  options: ForgeListOptions;
  repositories: ForgeRepositoryView[];
  onChange: Update;
}) {
  const open = signal(false);
  const active = () => {
    const initial = defaults(props.kind);
    return viewKey({ ...props.options, query: "", sort: initial.sort }) !== viewKey(initial);
  };
  const projectLabel = (id: string) => props.repositories.find((repo) => repo.projectId === id)?.projectName ?? t("forge.allProjects");
  const hosts = () => [...new Set(props.repositories.map((repo) => repo.host))];
  const draftFilter = () => {
    if (props.options.draft === undefined || props.options.draft === null) return "";
    return props.options.draft ? "only" : "hide";
  };
  return (
    <ForgePopup label={t("forge.filters")} icon="filter" testID="forge-filters"
      selected={active() || open()} open={open()} onOpenChange={open.set}>
      <Scroll class="max-h-[420px] min-h-0" contentClass="gap-2 p-3" style={{ width: isNarrow() ? undefined : 300 }}>
        <FilterSelect label={t("forge.state")} testID="forge-state" value={props.options.state}
          options={states[props.kind]} name={(value) => stateLabels[value]()} onSelect={(state) => props.onChange({ state })} />
        <FilterSelect label={t("forge.involvement")} testID="forge-involvement" value={props.options.involvement}
          options={involvements[props.kind]} name={(value) => involvementLabels[value]()}
          onSelect={(involvement) => props.onChange({ involvement })} />
        <If when={props.kind === "pullRequests"} else={
          <View class="min-w-0 flex-row items-center justify-between gap-2">
            <Txt size="small" tone="2">{t("forge.projects")}</Txt>
            <Menu label={t("forge.projects")} testID="forge-project" width="narrow" align="end"
              trigger={<MenuTrigger variant="control" label={t("forge.projects")} testID="forge-project" />}>
              <MenuItem label={t("forge.allProjects")} onSelect={() => props.onChange({ excludedProjects: [] })} />
              <Each of={props.repositories} key={(repo) => repo.projectId}>
                {(repo) => {
                  const id = () => repo().projectId;
                  const included = () => !props.options.excludedProjects.includes(id());
                  return <MenuItem label={repo().projectName} checkable checked={included()}
                    onSelect={() => props.onChange({ excludedProjects: included()
                      ? [...props.options.excludedProjects, id()]
                      : props.options.excludedProjects.filter((project) => project !== id()) })} />;
                }}
              </Each>
            </Menu>
          </View>
        }>
          <FilterSelect label={t("forge.projects")} testID="forge-project" value={props.options.projectId ?? ""}
            options={["", ...props.repositories.map((repo) => repo.projectId)]} name={projectLabel}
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
        <If when={props.kind === "issues"}>
          <FilterInput label={t("issue.assignees")} value={props.options.assignee ?? ""} testID="forge-assignee"
            onChange={(assignee) => props.onChange({ assignee: assignee || undefined })} />
        </If>
        <If when={props.kind === "issues"}>
          <FilterSelect label={t("forge.host")} testID="forge-host" value={props.options.host ?? ""}
          options={["", ...hosts()]} name={(value) => value || t("forge.all")}
          onSelect={(host) => props.onChange({ host: host || undefined })} />
        </If>
        <FilterInput label={t("issue.labels")} value={props.options.labels.join(",")} testID="forge-label"
          onChange={(value) => props.onChange({ labels: value.split(",").slice(0, 10) })} />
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
      <Menu label={t("forge.views")} testID="forge-views" align="end"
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
        onOpen={() => {}} onOpenChange={(value) => { if (!value) editing.set(null); }}
        closeLabel={t("common.close")} testID="forge-view-dialog"
        actions={<>
          <Button variant="outline" label={t("common.cancel")} onPress={() => editing.set(null)} />
          <Button label={t("forge.save")} variant="solid" disabled={!name().trim()} onPress={save} testID="forge-save-view" />
        </>}>
        <DialogField label={t("forge.viewName")}>
          <TextField value={name()} label={t("forge.viewName")} placeholder={t("forge.viewName")} width="full" autoFocus submitOnly
            onEdit={name.set} onCommit={save} testID="forge-view-name" />
        </DialogField>
      </Dialog>
    </>
  );
}
