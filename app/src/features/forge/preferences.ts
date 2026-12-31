import { t } from "nsh/i18n";
import { json, persisted } from "../../lib/persisted";
import { environmentName } from "../../shared/names";
import { environmentOf, LOCAL } from "../../store/session";
import type { ForgeListKind, ForgeListOptions, ForgeListSort, ForgeRepositoryView, ReviewScope } from "../../store/types";

export type ReviewFilter = Omit<ForgeListOptions, "kind">;

export const repositoryKey = (repository: Pick<ForgeRepositoryView, "envId" | "projectId">) =>
  `${repository.envId}/${repository.projectId}`;

export const machineLabel = (envId: string) => envId === LOCAL ? null : environmentName(environmentOf(envId), envId);

export function repositoryLabel(repository: ForgeRepositoryView): string {
  const machine = machineLabel(repository.envId);
  return machine ? t("forge.projectOn", { name: repository.projectName, env: machine }) : repository.projectName;
}

const projectKeyOf = (value: string) => value.includes("/") ? value : `${LOCAL}/${value}`;

export const scopeTitle: Record<ReviewScope, () => string> = {
  all: () => t("forge.all"),
  pullRequests: () => t("forge.pullRequests"),
  issues: () => t("forge.issues"),
};
export const reviewScopes = Object.keys(scopeTitle) as ReviewScope[];

const everyState: ReviewFilter["state"][] = ["open", "closed", "merged", "all"];
export const states: Record<ReviewScope, ReviewFilter["state"][]> = {
  all: everyState, pullRequests: everyState, issues: ["open", "closed", "all"],
};

const everyInvolvement: ReviewFilter["involvement"][] = ["all", "reviewing", "assigned", "authored", "mentioned"];
export const involvements: Record<ReviewScope, ReviewFilter["involvement"][]> = {
  all: everyInvolvement, pullRequests: everyInvolvement, issues: ["all", "assigned", "authored", "mentioned"],
};

const sharedSorts: ForgeListSort[] = ["updated", "newest"];
export const sorts: Record<ReviewScope, ForgeListSort[]> = {
  all: sharedSorts, issues: sharedSorts,
  pullRequests: [...sharedSorts, "oldest", "ready", "blocked", "largest", "smallest"],
};

const kinds: ForgeListKind[] = ["pullRequests", "issues"];
const reviewChoices = ["approved", "changes_requested", "required", "none"];
const checkChoices = ["success", "failure"];

export const emptyFilter: ReviewFilter = {
  state: "open", involvement: "all", sort: "updated", query: "", excludedProjects: [], labels: [],
};

const pullRequestOnly = (filter: ReviewFilter) => filter.state === "merged" || filter.involvement === "reviewing"
  || filter.draft != null || Boolean(filter.review || filter.checks);

export const listedKinds = (filter: ReviewFilter): ForgeListKind[] => pullRequestOnly(filter) ? ["pullRequests"] : kinds;

export function filterFor(scope: ReviewScope, filter: ReviewFilter): ReviewFilter {
  const sort = sorts[scope].includes(filter.sort) ? filter.sort : "updated";
  if (scope !== "issues" || !pullRequestOnly(filter)) return { ...filter, sort };
  return {
    ...filter, sort, state: filter.state === "merged" ? "closed" : filter.state,
    involvement: filter.involvement === "reviewing" ? "all" : filter.involvement,
    draft: undefined, review: undefined, checks: undefined,
  };
}

export function listOptions(kind: ForgeListKind, scope: ReviewScope, filter: ReviewFilter): ForgeListOptions {
  return { ...filter, kind, sort: sorts[kind === "issues" ? "issues" : scope].includes(filter.sort) ? filter.sort : "updated" };
}

export type SavedView = { id: string; name: string; scope: ReviewScope; filter: ReviewFilter };

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

function option<T extends string>(values: T[], value: unknown): T | undefined {
  return values.find((item) => item === value);
}

const graphemes = typeof Intl.Segmenter === "function" ? new Intl.Segmenter(undefined, { granularity: "grapheme" }) : undefined;
export function boundFilterText(value: string): string {
  if (value.length <= 200) return value;
  let end = 0;
  for (const segment of graphemes ? Array.from(graphemes.segment(value), ({ segment }) => segment) : value) {
    if (end + segment.length > 200) break;
    end += segment.length;
  }
  return value.slice(0, end);
}

const text = (value: unknown) => typeof value === "string" ? boundFilterText(value) : undefined;
export const labelLimit = 10;
const list = (value: unknown, limit: number): string[] =>
  Array.isArray(value) ? value.flatMap((item) => text(item) ?? []).slice(0, limit) : [];

function readFilter(scope: ReviewScope, value: unknown): ReviewFilter | undefined {
  if (!isRecord(value)) return undefined;
  const state = option(states[scope], value.state);
  const involvement = option(involvements[scope], value.involvement);
  const sort = option(sorts[scope], value.sort);
  if (!state || !involvement || !sort || typeof value.query !== "string") return undefined;
  const project = text(value.projectId);
  return {
    state, involvement, sort, query: boundFilterText(value.query),
    projectId: project === undefined ? undefined : projectKeyOf(project),
    excludedProjects: list(value.excludedProjects, 100).map(projectKeyOf),
    host: text(value.host), draft: typeof value.draft === "boolean" ? value.draft : undefined,
    review: option(reviewChoices, value.review), checks: option(checkChoices, value.checks),
    author: text(value.author), assignee: text(value.assignee), labels: list(value.labels, labelLimit),
  };
}

function readView(entry: unknown, scope: ReviewScope | undefined, filter: (entry: Record<string, unknown>) => unknown): SavedView[] {
  if (!scope || !isRecord(entry) || typeof entry.id !== "string" || typeof entry.name !== "string") return [];
  const saved = readFilter(scope, filter(entry));
  return saved ? [{ id: entry.id, name: entry.name, scope, filter: saved }] : [];
}

const viewsPerKind = kinds.map((kind) => persisted<SavedView[]>(`forge-${kind}-views`, [], json((value) =>
  Array.isArray(value) ? value.flatMap((entry) => readView(entry, kind, ({ options }) => options)) : undefined)));

const savedViews = persisted<SavedView[] | null>("review-views", null, json((value) =>
  Array.isArray(value) ? value.flatMap((entry) => readView(entry, isRecord(entry) ? option(reviewScopes, entry.scope) : undefined, ({ filter }) => filter)) : undefined));

export const reviewFilter = persisted<ReviewFilter>("review-filter", emptyFilter, json((value) => readFilter("pullRequests", value)));
export const reviewViews = () => savedViews() ?? viewsPerKind.flatMap((views) => views());
export const updateReviewViews = (change: (views: SavedView[]) => SavedView[]) => savedViews.set(change(reviewViews()));

export function filterKey(filter: ReviewFilter): string {
  return JSON.stringify([
    filter.state, filter.involvement, filter.sort, filter.query, filter.projectId, [...filter.excludedProjects].sort(), filter.host,
    filter.draft, filter.review, filter.checks, filter.author, filter.assignee, [...filter.labels].sort(),
  ]);
}

export const isFiltered = (filter: ReviewFilter) => filterKey({ ...filter, query: "", sort: "updated" }) !== filterKey(emptyFilter);
