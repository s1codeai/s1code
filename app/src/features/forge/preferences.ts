import { t } from "nsh/i18n";
import { json, persisted } from "../../lib/persisted";
import { environmentName } from "../../shared/names";
import { environmentOf, LOCAL } from "../../store/session";
import type { ForgeListKind, ForgeListOptions, ForgeListSort, ForgeRepositoryView } from "../../store/types";

export const repositoryKey = (repository: Pick<ForgeRepositoryView, "envId" | "projectId">) =>
  `${repository.envId}/${repository.projectId}`;

export const machineLabel = (envId: string) => envId === LOCAL ? null : environmentName(environmentOf(envId), envId);

export function repositoryLabel(repository: ForgeRepositoryView): string {
  const machine = machineLabel(repository.envId);
  return machine ? t("forge.projectOn", { name: repository.projectName, env: machine }) : repository.projectName;
}

const projectKeyOf = (value: string) => value.includes("/") ? value : `${LOCAL}/${value}`;

export const listTitle: Record<ForgeListKind, () => string> = {
  pullRequests: () => t("forge.pullRequests"),
  issues: () => t("forge.issues"),
};

export const states: Record<ForgeListKind, ForgeListOptions["state"][]> = {
  pullRequests: ["open", "closed", "merged", "all"],
  issues: ["open", "closed", "all"],
};

export const involvements: Record<ForgeListKind, ForgeListOptions["involvement"][]> = {
  pullRequests: ["all", "reviewing", "authored"],
  issues: ["all", "assigned", "authored", "mentioned"],
};

export const sorts: Record<ForgeListKind, ForgeListSort[]> = {
  pullRequests: ["ready", "blocked", "updated", "newest", "oldest", "largest", "smallest"],
  issues: ["updated", "newest"],
};

export function defaults(kind: ForgeListKind): ForgeListOptions {
  return {
    kind, state: "open", involvement: "all", sort: kind === "issues" ? "updated" : "ready",
    query: "", excludedProjects: [], labels: [],
  };
}

export type SavedView = { id: string; name: string; options: ForgeListOptions };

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

function readOptions(kind: ForgeListKind, value: unknown): ForgeListOptions | undefined {
  if (!isRecord(value) || value.kind !== kind) return undefined;
  const state = option(states[kind], value.state);
  const involvement = option(involvements[kind], value.involvement);
  const sort = option(sorts[kind], value.sort);
  if (!state || !involvement || !sort || typeof value.query !== "string") return undefined;
  const project = text(value.projectId);
  return {
    kind, state, involvement, sort, query: boundFilterText(value.query),
    projectId: project === undefined ? undefined : projectKeyOf(project),
    excludedProjects: list(value.excludedProjects, 100).map(projectKeyOf),
    host: text(value.host), draft: typeof value.draft === "boolean" ? value.draft : undefined,
    review: option(["approved", "changes_requested", "required", "none"], value.review),
    checks: option(["success", "failure"], value.checks),
    author: text(value.author), assignee: text(value.assignee), labels: list(value.labels, kind === "issues" ? 20 : labelLimit),
  };
}

function settings(kind: ForgeListKind) {
  return {
    options: persisted(`forge-${kind}-options`, defaults(kind), json((value) => readOptions(kind, value))),
    views: persisted<SavedView[]>(`forge-${kind}-views`, [], json((value) => {
      if (!Array.isArray(value)) return undefined;
      return value.flatMap((entry) => {
        if (!isRecord(entry) || typeof entry.id !== "string" || typeof entry.name !== "string") return [];
        const options = readOptions(kind, entry.options);
        return options ? [{ id: entry.id, name: entry.name, options }] : [];
      });
    })),
  };
}

export const preferences = { pullRequests: settings("pullRequests"), issues: settings("issues") };

export function viewKey(options: ForgeListOptions): string {
  return JSON.stringify([
    options.kind, options.state, options.involvement, options.sort, options.query,
    options.projectId, [...options.excludedProjects].sort(), options.host, options.draft,
    options.review, options.checks, options.author, options.assignee, [...options.labels].sort(),
  ]);
}
