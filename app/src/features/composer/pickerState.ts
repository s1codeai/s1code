import { cleanup, computed, signal, untracked, type Signal } from "nsh";
import { watch } from "../../lib/reactive";
import { groupBy, rememberRecent } from "../../lib/collections";
import { threadKey } from "../../store/session";
import { pending } from "../../lib/timers";
import { persist } from "../../shared/feedback";
import { agentSettings, saveAgentSettings } from "../../store/settings";
import { pickerSelection, threadModel, visibleModels, type SelectionResolver } from "../../store/models";
import type { AgentView, ModelSelectionView, ModelView } from "../../store/types";
import type { ThreadScope } from "../thread/scope";
import { defaultVariant, includesModel, modelChoices, modelMatchRank, type ModelChoice } from "./modelChoices";

export type PickerNavigation = { tab?: string; query?: string; more?: boolean; catalog?: boolean };
export type PickerPanel = Signal<PickerNavigation | null>;

export const favoritesTab = ":favorites";

const featuredScenarios = new Set(["import-stream", "parser-guardrails", "report-polish", "diagnostic-refactor", "compatibility-spike"]);

export type ModelRow = { agent: AgentView; model?: ModelView; choice: ModelChoice; source?: string; favoriteId: string; favorite: boolean };

export const rowKey = (row: ModelRow) => `${row.agent.agentId}/${row.choice.modelId}`;

function agentRows(agent: AgentView, envId: string): ModelRow[] {
  const models = visibleModels(agent);
  const favorites = new Set(agentSettings(agent.agentId, envId).favoriteModels);
  const byId = new Map(models.map((model) => [model.modelId, model]));
  const choices = modelChoices(models);
  const names = new Set<string>();
  const duplicates = new Set<string>();
  for (const { name } of choices) {
    if (names.has(name)) duplicates.add(name);
    names.add(name);
  }
  return choices.map((choice) => {
    const favoriteId = [choice.modelId, ...choice.variants.map((variant) => variant.modelId)].find((id) => favorites.has(id));
    const source = duplicates.has(choice.name) ? choice.modelId.split("/")[0] : undefined;
    return { agent, model: byId.get(choice.modelId), choice, source, favoriteId: favoriteId ?? defaultVariant(choice), favorite: favoriteId !== undefined };
  }).sort((left, right) => Number(right.favorite) - Number(left.favorite));
}

const same = (left: ModelSelectionView, right: ModelSelectionView | undefined | null) =>
  left.agentId === right?.agentId && left.modelId === right.modelId && left.effort === right.effort && left.serviceTier === right.serviceTier;

type ModelScope = Pick<ThreadScope, "thread" | "queued">;

const chosenModels = signal(new Map<string, ModelSelectionView>());

const queuedModel = (scope: ModelScope) => scope.queued().findLast((item) => item.selection)?.selection;

const chosenModel = (scope: ModelScope) => {
  const thread = scope.thread();
  const choice = thread && chosenModels().get(threadKey(thread));
  return choice && !same(choice, queuedModel(scope) ?? threadModel(thread)) ? choice : undefined;
};

export function pendingModel(scope: ModelScope) {
  return scope.thread() && (chosenModel(scope) ?? queuedModel(scope));
}

export function dropSettledChoice(scope: ModelScope) {
  if (!chosenModel(scope)) chooseModel(scope);
}

export function chooseModel(scope: ModelScope, choice?: ModelSelectionView) {
  const thread = scope.thread();
  if (!thread) return;
  const key = threadKey(thread);
  chosenModels.update(current => {
    if (!choice && !current.has(key)) return current;
    const next = new Map(current);
    if (!choice || same(choice, queuedModel(scope) ?? threadModel(thread))) next.delete(key);
    else rememberRecent(next, key, choice, 50);
    return next;
  });
}

export type CommitTiming = "now" | "soon" | "held";

export type ChooseModel = (selection: ModelSelectionView) => void | Promise<void>;

const settleDelay = 180;

function selectionDraft(props: PickerSource) {
  const draft = signal<ModelSelectionView | null>(null);
  const sending = pending();
  let unsent: (() => void) | undefined;
  const clear = () => {
    draft.set(null);
    props.preview(null);
  };
  const send = (next: ModelSelectionView) => {
    unsent = undefined;
    const saved = props.onChoose(next);
    if (!saved) return clear();
    const done = () => { if (untracked(draft) === next) clear(); };
    void saved.then(done, done);
  };
  watch(() => props.selection, (current) => {
    const held = untracked(draft);
    if (held && !unsent && same(held, current)) clear();
  });
  cleanup(() => {
    unsent?.();
    clear();
  });
  return {
    current: () => draft() ?? props.selection,
    choose: (next: ModelSelectionView, timing: CommitTiming = "now") => {
      sending.cancel();
      unsent = undefined;
      draft.set(next);
      if (timing === "held") return;
      props.preview(next);
      if (timing === "now" || props.switchingContext) return send(next);
      const { envId, owner } = props;
      unsent = () => {
        unsent = undefined;
        if (envId === props.envId && owner === props.owner) send(next);
        else clear();
      };
      sending.after(settleDelay, unsent);
    },
  };
}

export type PickerSource = {
  envId: string;
  catalog: AgentView[];
  panel: PickerPanel;
  selection?: ModelSelectionView;
  agentLockReason?: string;
  switchingContext?: boolean;
  resolveSelection?: SelectionResolver;
  owner?: string;
  preview: (selection: ModelSelectionView | null) => void;
  onChoose: ChooseModel;
};

export const selectionResolver = (props: Pick<PickerSource, "envId" | "resolveSelection">): SelectionResolver =>
  props.resolveSelection ?? ((agentId, modelId, current) => pickerSelection(props.envId, agentId, modelId, current));

export type PickerState = ReturnType<typeof pickerState>;

export function pickerState(props: PickerSource) {
  const resolve = selectionResolver(props);
  const { current, choose } = selectionDraft(props);
  const agents = computed(() => props.catalog.filter((agent) => agent.enabled));
  const currentId = () => current()?.agentId;
  const active = computed(() => agents().find((entry) => entry.agentId === currentId()));
  const selectable = (agent: AgentView) => agent.available && (!props.agentLockReason || agent.agentId === currentId());
  const isSelected = (row: ModelRow) => row.agent.agentId === currentId() && includesModel(row.choice, current()?.modelId);
  const allRows = computed(() => agents().filter((entry) => entry.available).flatMap((entry) => agentRows(entry, props.envId)));
  const favorites = computed(() => allRows().filter((row) => row.favorite && selectable(row.agent)));
  const startTab = untracked(() => favorites().length > 1 && favorites().some(isSelected) ? favoritesTab : undefined);
  const tab = () => props.panel()?.tab ?? startTab;
  const change = (patch: PickerNavigation) => props.panel.update((view) => view && { ...view, ...patch });

  const searching = () => props.panel()?.catalog === true;
  const query = () => props.panel()?.query ?? "";
  const typeToSearch = (text: string) => {
    if (text.trim()) change({ catalog: true, query: (searching() ? query() : "") + text });
  };
  const needle = computed(() => query().trim().toLowerCase());
  const wheelTab = () => tab() === favoritesTab && favorites().length > 0 ? favoritesTab : currentId();
  const focus = computed(() => searching() ? tab() ?? currentId() : wheelTab());
  const browsed = computed(() => agents().find((entry) => entry.agentId === focus() && selectable(entry)) ?? active());

  const rowsByAgent = computed(() => groupBy(allRows(), row => row.agent.agentId));
  const rowsOf = (id: string | undefined) => id === undefined ? [] : rowsByAgent().get(id) ?? [];
  const main = (agent: AgentView | undefined, rows: ModelRow[]) => {
    const shown = rows.filter((row) => row.favorite || !row.model?.more);
    if (agent?.kind !== "fake" || shown.length < rows.length) return shown;
    return shown.filter((row) => row.favorite || featuredScenarios.has(row.choice.modelId));
  };
  const opened = untracked(() => new Map(agents().flatMap((agent) => main(agent, rowsOf(agent.agentId))).map((row, index) => [rowKey(row), index])));
  const place = (row: ModelRow) => opened.get(rowKey(row)) ?? -1;
  const settled = (rows: ModelRow[]) => [...rows].sort((left, right) => place(left) - place(right));
  const browsedRows = computed(() => rowsOf(browsed()?.agentId));
  const more = computed(() => browsedRows().filter((row) => !row.favorite && row.model?.more));
  const fold = () => !needle() && focus() !== favoritesTab && more().length > 0;
  const moreOpen = () => props.panel()?.more ?? (focus() === currentId() && more().some(isSelected));
  const direct = computed(() => {
    const term = needle();
    if (!term) return focus() === favoritesTab ? favorites() : main(browsed(), browsedRows());
    return allRows()
      .map((row) => ({ row, rank: modelMatchRank(row.choice, term, row.agent.name) }))
      .filter(({ rank }) => rank > 0)
      .sort((a, b) => b.rank - a.rank || Number(b.row.favorite) - Number(a.row.favorite))
      .map(({ row }) => row);
  });
  const list = computed(() => fold() && moreOpen() ? [...direct(), ...more()] : direct());
  const wheel = computed(() => {
    const own = rowsOf(currentId());
    const rows = settled(wheelTab() === favoritesTab ? favorites() : main(active(), own));
    const missing = rows.some(isSelected) ? undefined : own.find(isSelected);
    return missing ? [missing, ...rows] : rows;
  });

  const selectedRow = computed(() => rowsOf(currentId()).find(isSelected));
  const favoriteTarget = (row: ModelRow) => !row.favorite && isSelected(row) ? current()?.modelId ?? row.favoriteId : row.favoriteId;
  const toggleFavorite = (row: ModelRow) => persist(saveAgentSettings(row.agent.agentId, {
    modelFavorite: { modelId: favoriteTarget(row), favorite: !row.favorite },
  }, props.envId));

  const pick = (row: ModelRow, timing?: CommitTiming) => {
    if (!selectable(row.agent)) return;
    const previous = resolve(row.agent.agentId, undefined, current());
    const exact = row.choice.variants.find((variant) => variant.modelId.toLowerCase() === needle());
    const remembered = row.choice.variants.find((variant) => variant.modelId === previous.modelId);
    const next = resolve(row.agent.agentId, exact?.modelId ?? remembered?.modelId ?? row.favoriteId, current());
    if (searching()) {
      const stay = focus() === favoritesTab && !needle();
      change({ catalog: false, query: undefined, more: undefined, tab: stay ? favoritesTab : row.agent.agentId });
    }
    choose(next, timing);
  };
  const step = (by: number) => {
    const rows = wheel();
    const at = rows.findIndex(isSelected);
    const next = rows[Math.max(0, Math.min(rows.length - 1, at + by))];
    if (next && !isSelected(next)) pick(next, "soon");
  };
  const open = (id: string, timing?: CommitTiming) => {
    if (searching()) return change({ tab: id, query: "", more: id === focus() ? moreOpen() : undefined });
    change({ tab: id });
    if (id !== favoritesTab && id !== currentId()) choose(resolve(id, undefined, current()), timing);
  };
  const cycle = (by: number) => {
    const tabs = [...(favorites().length || searching() ? [favoritesTab] : []), ...agents().filter(selectable).map((entry) => entry.agentId)];
    const at = Math.max(0, tabs.indexOf(focus() ?? ""));
    const next = tabs[(at + by + tabs.length) % tabs.length];
    if (next) open(next, "soon");
  };
  return {
    resolve, current, choose, agents, currentId, active, selectable, isSelected, favorites, change,
    searching, query, typeToSearch, needle, focus, browsed, browsedRows, more, fold, moreOpen, direct, list, wheel,
    selectedRow, favoriteTarget, toggleFavorite,
    pick, step, open, cycle,
  };
}
