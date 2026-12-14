import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import type { ForgeEntryView, ForgeListOptions, ForgeRepositoryView } from "../../store/types";
import { repositoryKey } from "./preferences";

type Group = { key: string; label?: string; rows: ForgeEntryView[] };
const prGroups = [
  { key: "authored", label: () => t("review.authored") },
  { key: "reviewRequested", label: () => t("review.reviewRequested") },
  { key: "others", label: () => t("review.others") },
] as const;

export function listGroups(options: ForgeListOptions, rows: ForgeEntryView[], repositories: ForgeRepositoryView[]): Group[] {
  if (options.kind === "pullRequests") {
    if (options.involvement !== "all" || options.query.trim()) return [{ key: "results", rows }];
    return prGroups.map(({ key, label }) => ({
      key, label: label(), rows: rows.filter((row) => (row.group ?? "others") === key),
    })).filter((group) => group.rows.length);
  }
  const groups = new Map<string, ForgeEntryView[]>();
  const byTracker = (repo: { envId: string; host: string }) => JSON.stringify([repo.envId, repo.host.toLowerCase()]);
  for (const row of rows) {
    const key = byTracker(row.target);
    const group = groups.get(key);
    if (group) group.push(row);
    else groups.set(key, [row]);
  }
  const counts = new Map<string, number>();
  const excluded = new Set(options.excludedProjects);
  for (const repo of repositories) {
    if (excluded.has(repositoryKey(repo))) continue;
    const key = byTracker(repo);
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  return Array.from(groups, ([key, entries]) => {
    const host = entries[0]?.target.host ?? "";
    const count = counts.get(key) ?? 0;
    return { key, rows: entries, label: tn("review.trackerGroup", count, { host }) };
  });
}
