import { computed, signal } from "nsh";
import { t } from "nsh/i18n";
import { json, persisted } from "../../lib/persisted";
import { shareInFlight, watch } from "../../lib/reactive";
import { mainFeed } from "../../store/feed";
import { currentEnvId, currentThread, currentTurns } from "../../store/selection";
import { isOnline, LOCAL, rootOf, settingsIn, threadKey } from "../../store/session";
import type { DiffScope, FailureCode, GitCommitView, GitDiffOptions, GitDiffView, ThreadView } from "../../store/types";
import { gitCommits, gitDiff, gitRefs, recentGitDiff } from "../../store/workbench";
import { availableCheckout, summaryOf } from "./git";
import { patchLineTotals, turnPatch, turnsWithEdits, type PatchEdit } from "./patch";

type Selection = { scope: DiffScope; turn: string | null; commit: GitCommitView | null; base?: string; fallback?: boolean };
type Loaded = { key: string; checkout: string; view: GitDiffView; at: number; options?: GitDiffOptions };
const defaultSelection: Selection = { scope: "base", turn: null, commit: null };
const selections = signal(new Map<string, Selection>());
const checkoutKey = (thread: ThreadView) => JSON.stringify([threadKey(thread), rootOf(thread)]);
const selectionFor = (thread = currentThread()) => thread ? selections().get(threadKey(thread)) ?? defaultSelection : defaultSelection;
function select(thread: ThreadView | undefined, change: Partial<Selection>) {
  if (!thread) return;
  selections.update((current) => new Map(current).set(threadKey(thread), { ...selectionFor(thread), ...change }));
}
type LargeFile = { kind: "loading" | "error" } | { kind: "loaded"; patch: string };

export const scope = () => selectionFor().scope;
export const turnId = () => selectionFor().turn;
export const commit = Object.assign(() => selectionFor().commit, {
  set: (value: GitCommitView | null) => select(currentThread(), { commit: value }),
});
export const selectionFallback = () => selectionFor().fallback === true;
export const tree = persisted("diff-options", { tree: false }, json((data) => {
  if (!data || typeof data !== "object" || !("tree" in data) || typeof data.tree !== "boolean") return undefined;
  return { tree: data.tree };
}));
export const wrapOverride = signal<boolean | null>(null);
export const whitespaceOverride = signal<boolean | null>(null);
export const diffEnvironment = () => currentEnvId() ?? LOCAL;
export const diffSettings = () => settingsIn(diffEnvironment()).diff;
export const wrapLines = (envId = diffEnvironment()) => wrapOverride() ?? settingsIn(envId).diff.wrapLines;
export const ignoreWhitespace = (envId = diffEnvironment()) => whitespaceOverride() ?? settingsIn(envId).diff.ignoreWhitespace;

export function trackDiffDefaults() {
  watch(computed(() => [diffEnvironment(), diffSettings().ignoreWhitespace].join(":")), () => whitespaceOverride.set(null));
  watch(computed(() => [diffEnvironment(), diffSettings().wrapLines].join(":")), () => wrapOverride.set(null));
}

const previous = signal<Loaded | null>(null);
const failures = signal(new Map<string, FailureCode>());
const reads = signal(new Set<string>());
const loadedForSelection = computed(() => {
  const thread = currentThread();
  const key = comparisonKey();
  if (!thread || !key) return null;
  const last = previous();
  if (fromHunks()) {
    const patch = localPatch();
    if (!patch) return null;
    return { key, checkout: checkoutKey(thread), view: { ...emptyDiff(), patch }, at: Date.now() };
  }
  if (last?.key === key) return last;
  const view = recentGitDiff(key);
  return view ? { key, checkout: checkoutKey(thread), view, at: view.loadedAt ?? Date.now(), options: request(thread) } : null;
});
const display = () => {
  const thread = currentThread();
  const last = previous();
  return loadedForSelection() ?? (thread && last?.checkout === checkoutKey(thread) ? last : null);
};
export const loaded = () => display()?.view;
export const displayedDiffKey = () => display()?.key ?? null;
export const displayedPlace = computed(() => {
  const key = displayedDiffKey();
  if (key === null) return null;
  const [thread, root, options]: [string, string | null, GitDiffOptions] = JSON.parse(key);
  return JSON.stringify(["diff", thread, root, { ...options, ignoreWhitespace: undefined }]);
});
export const firstLoadFinished = () => loaded() !== undefined || diffError() !== undefined;
export const diffError = (): FailureCode | undefined =>
  fromHunks() && !localPatch() ? "notFound" : failures().get(comparisonKey() ?? "");
export const loading = () => reads().has(comparisonKey() ?? "");
export const loadedAt = () => display()?.at;
export const diffOffline = () => !isOnline(currentThread()?.envId ?? diffEnvironment());

type Menus = { refs?: Awaited<ReturnType<typeof gitRefs>>; commits?: Awaited<ReturnType<typeof gitCommits>> };
const menus = signal(new Map<string, Menus>());
const menuKey = computed(() => {
  const thread = currentThread();
  return thread ? JSON.stringify([checkoutKey(thread), baseFor(thread)]) : "";
});
export const refs = () => menus().get(menuKey())?.refs;
export const history = () => menus().get(menuKey())?.commits;
const expanded = signal(new Map<string, Map<string, LargeFile>>());
const noExpanded: ReadonlyMap<string, LargeFile> = new Map();
export const largeFiles = () => expanded().get(displayedDiffKey() ?? "") ?? noExpanded;

export function requestDiffScope(next: DiffScope, turn: string | null = null) {
  select(currentThread(), { scope: next, turn, fallback: false });
}

const edits = computed((): PatchEdit[] => mainFeed.itemIdsOfKind("editDiff").flatMap(id => {
  const value = mainFeed.layout(id);
  if (value?.status !== "completed") return [];
  return [{ path: value.newPath ?? value.path, turnId: value.turnId, hunks: () => mainFeed.item(id)?.hunks ?? [] }];
}));

export const baseFor = (thread: ThreadView) => selectionFor(thread).base;
export const baseHint = (thread: ThreadView) =>
  summaryOf(thread)?.baseRef ?? thread.gitStatus?.branchChanges?.baseRef;

export function selectDiffBase(thread: ThreadView, base?: string) {
  if (baseFor(thread) !== base || selectionFor(thread).fallback) select(thread, { base, fallback: false });
}

export function panelTurns(): string[] {
  const edited = turnsWithEdits(edits());
  return currentTurns()
    .filter((turn) => (turn.checkpointFiles ? turn.checkpointFiles.length > 0 : edited.has(turn.turnId)))
    .map((turn) => turn.turnId);
}

function chosenTurn(): string | null {
  return turnId() ?? currentTurns().at(-1)?.turnId ?? null;
}

export const hasCheckpoints = computed(() => currentTurns().some(turn => turn.checkpointFiles != null));

export const fromHunks = computed(() => {
  if (scope() !== "turn") return false;
  const chosen = chosenTurn();
  return chosen === null || currentTurns().findLast(turn => turn.turnId === chosen)?.checkpointFiles == null;
});

const localPatch = computed(() => {
  if (!fromHunks()) return "";
  const chosen = chosenTurn();
  return chosen ? turnPatch(edits(), chosen, rootOf(currentThread())) : "";
});

function request(thread: ThreadView): GitDiffOptions {
  return {
    scope: scope(),
    base: scope() === "base" ? baseFor(thread) : undefined,
    commit: scope() === "commit" ? commit()?.sha : undefined,
    turnId: scope() === "turn" ? chosenTurn() ?? undefined : undefined,
    ignoreWhitespace: !fromHunks() && ignoreWhitespace(),
  };
}

function emptyDiff(error: FailureCode | null = null): GitDiffView {
  return { patch: "", files: [], baseRef: null, truncated: false, error, invalidRef: null, loadedAt: null };
}

function comparisonKey(thread = currentThread()): string | null {
  if (!thread) return null;
  return JSON.stringify([threadKey(thread), rootOf(thread), request(thread), fromHunks()]);
}

export function diffRequest() {
  const thread = currentThread();
  if (!thread || diffOffline() || fromHunks() || !availableCheckout(thread)) return null;
  const options = request(thread);
  const comparison = comparisonKey(thread);
  if (!comparison) return null;
  const status = thread.gitStatus;
  const key = JSON.stringify([comparison, status?.headSha, status?.branch, status?.workingTree,
    status?.dirtyFiles, status?.branchChanges,
    scope() === "turn" || scope() === "thread" ? currentTurns().at(-1)?.checkpointFiles : null,
  ]);
  return { thread, key, comparison, options };
}

function fallback(thread: ThreadView) {
  select(thread, { ...defaultSelection, base: undefined, fallback: true });
}

function invalidSelection(options: GitDiffOptions, view: GitDiffView) {
  return view.invalidRef != null && (options.scope === "commit" || (options.scope === "base" && options.base !== undefined));
}

export function retainDisplayedDiff() {
  const current = loadedForSelection();
  if (current) previous.set(current);
}

type Request = NonNullable<ReturnType<typeof diffRequest>>;
const readDiff = shareInFlight((target: Request) => target.comparison, async (target) => {
  const { thread, options, comparison } = target;
  reads.update((current) => new Set(current).add(comparison));
  try {
    const view = await gitDiff(thread, { ...options, cacheKey: comparison }).catch(() => emptyDiff("internal"));
    if (!isOnline(thread.envId)) return;
    const error = view.error;
    if (error) {
      if (comparisonKey() === comparison && invalidSelection(options, view)) fallback(thread);
      else failures.update((current) => new Map(current).set(comparison, error));
      return;
    }
    failures.update((current) => {
      if (!current.has(comparison)) return current;
      const next = new Map(current);
      next.delete(comparison);
      return next;
    });
    if (comparisonKey() === comparison) previous.set({ key: comparison, checkout: checkoutKey(thread), view, at: view.loadedAt ?? Date.now(), options });
  } finally {
    reads.update((current) => {
      const next = new Set(current);
      next.delete(comparison);
      return next;
    });
  }
});

export function validateDiffSelection() {
  const thread = currentThread();
  const turn = turnId();
  if (!thread || scope() !== "turn" || !turn || !currentTurns().length) return;
  if (!currentTurns().some((entry) => entry.turnId === turn)) fallback(thread);
}

export function load() {
  const target = diffRequest();
  retainDisplayedDiff();
  if (!target || loading()) return;
  void readDiff(target);
}

export function loadLargeHere(path: string) {
  const thread = currentThread();
  const shown = display();
  if (!thread || !shown?.options || diffOffline() || largeFiles().get(path)?.kind === "loading") return;
  const { key, options } = shown;
  const update = (value: LargeFile) => expanded.update((current) =>
    new Map(current).set(key, new Map(current.get(key)).set(path, value)));
  update({ kind: "loading" });
  void gitDiff(thread, { ...options, path }).then((view) => {
    update(view.error || !view.patch ? { kind: "error" } : { kind: "loaded", patch: view.patch });
  }, () => update({ kind: "error" }));
}

export const loadMenus = shareInFlight((kind: keyof Menus) => JSON.stringify([menuKey(), kind]), async (kind) => {
  const thread = currentThread();
  if (!thread || diffOffline() || !availableCheckout(thread)) return;
  const key = menuKey();
  const part = kind === "refs"
    ? { refs: await gitRefs(thread).catch(() => ({ defaultBase: null, branches: [], error: "internal" as const })) }
    : { commits: await gitCommits(thread, baseFor(thread)).catch(() => ({ commits: [], error: "internal" as const })) };
  menus.update((current) => new Map(current).set(key, { ...current.get(key), ...part }));
});

export function scopeLabel(): string {
  if (scope() === "uncommitted") return t("diff.scope.uncommitted");
  if (scope() === "turn") {
    const id = turnId();
    if (!id) return t("diff.scope.latestTurn");
    const number = currentTurns().findIndex((turn) => turn.turnId === id) + 1;
    return number ? t("diff.scope.turnNumber", { n: String(number) }) : t("diff.scope.turn");
  }
  if (scope() === "thread") return t("diff.scope.thread");
  if (scope() === "commit") return commit()?.short ?? t("diff.scope.commit");
  return t("diff.scope.base");
}

export function emptyText(): string {
  if (scope() === "uncommitted") return t("diff.empty.uncommitted");
  if (scope() === "turn") return t("diff.empty.turn");
  if (scope() === "thread") return t("diff.empty.thread");
  if (scope() === "commit") return t("diff.empty.commit");
  return t("diff.empty.base", { base: loaded()?.baseRef ?? "base" });
}

export function fileTotals(files: GitDiffView["files"], selected?: ReadonlySet<string>) {
  let added = 0;
  let removed = 0;
  for (const file of files) {
    if (selected && !selected.has(file.path)) continue;
    added += file.additions;
    removed += file.deletions;
  }
  return { added, removed };
}

export const totals = computed(() => {
  const view = loaded();
  return view?.files.length ? fileTotals(view.files) : patchLineTotals(view?.patch ?? "");
});
