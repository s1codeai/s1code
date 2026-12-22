import { computed } from "nsh";
import { browseForge, recentForgeList, refreshForge } from "../../store/forge";
import { environments, projectKey, workspaces } from "../../store/session";
import type { ForgeListKind, ForgeListOptions, ForgeListView } from "../../store/types";
import { progressiveResource } from "../../lib/snapshot";
import { latest, task, watch } from "../../lib/reactive";
import { useForgeLiveRefresh } from "./liveRefresh";

export const onlineIds = () => environments().filter((env) => env.connection === "online").map((env) => env.envId);
export const anyOnline = () => onlineIds().length > 0;

const pagesRead: Partial<Record<ForgeListKind, { options: string; pages: number }>> = {};

function pagesOf(options: ForgeListOptions) {
  const key = JSON.stringify(options);
  const saved = pagesRead[options.kind];
  if (saved?.options === key) return saved;
  const next = { options: key, pages: 1 };
  pagesRead[options.kind] = next;
  return next;
}

class ListRefreshError extends Error {
  readonly page: ForgeListView;

  constructor(page: ForgeListView) {
    super("forge.refresh");
    this.page = page;
  }
}

const failedPage = (page: ForgeListView) => Boolean(page.error || page.failures.length);

type Loaded = { key: string; page: ForgeListView; continuationFailed: boolean };

export function useForgeList(kind: ForgeListKind, options: () => ForgeListOptions | null) {
  const request = computed(() => {
    const value = options();
    return value && anyOnline() ? JSON.stringify([value, onlineIds(),
      workspaces().map((project) => [projectKey(project), project.workspaceRoot, project.name, project.cloneStatus?.phase])]) : null;
  });
  const generation = latest();
  let invalidating = false;
  const snapshot = computed(() => {
    const key = request();
    return key ? recentForgeList(kind, key) : null;
  });
  const result = progressiveResource<Loaded>(request, async (key, info, show) => {
    generation();
    const wanted = options();
    if (!wanted) throw new Error("Missing list options");
    const { pages } = pagesOf(wanted);
    const manual = invalidating;
    invalidating = false;
    const saved = snapshot();
    if (saved?.fresh && !info.refetching && !manual) return { key, page: saved.value, continuationFailed: false };
    const progress = (page: ForgeListView) => {
      if (!saved && !info.refetching) show({ key, page, continuationFailed: false });
    };
    let page = await (manual ? refreshForge(wanted, key) : browseForge(wanted, key, false, progress));
    const transient = page.failures.every(({ reason }) => reason === "rateLimited" || reason === "unreachable")
      && (!page.error || page.error === "disconnected" || page.error === "remoteTimeout");
    if ((info.refetching || saved) && !page.rows.length && transient && failedPage(page)) throw new ListRefreshError(page);
    let continuationFailed = false;
    for (let index = 1; index < pages && page.hasMore && !info.signal.aborted; index++) {
      const next = await browseForge(wanted, key, true);
      page = next.error ? { ...page, error: next.error } : next;
      if (failedPage(next)) {
        continuationFailed = true;
        break;
      }
    }
    return { key, page, continuationFailed };
  });
  const data = (): ForgeListView | null => {
    const current = result();
    const page = current && current.key === request() ? current.page : snapshot()?.value;
    if (!page) return null;
    const failure = result.error();
    if (failure instanceof ListRefreshError) {
      return { ...page, error: failure.page.error, failures: failure.page.failures, hasMore: false };
    }
    return page;
  };
  const more = task(async () => {
    const key = request();
    const wanted = options();
    const previous = data();
    if (!key || !wanted || !previous?.hasMore || result.loading()) return;
    const current = generation();
    const value = await browseForge(wanted, key, true);
    if (key !== request() || !current()) return;
    const continuationFailed = failedPage(value);
    if (!continuationFailed) pagesOf(wanted).pages++;
    result.mutate({ key, page: value.error ? { ...previous, error: value.error } : value, continuationFailed });
  });
  const enabled = () => request() !== null;
  const refresh = () => { if (enabled()) result.refetch(); };
  let repositories = new Map<string, string | undefined>();
  watch(workspaces, (projects) => {
    const next = new Map(projects.map((project) => [projectKey(project), project.repositoryIdentity?.canonicalKey]));
    const changed = projects.some((project) => {
      const key = projectKey(project);
      const previous = repositories.get(key);
      return previous !== undefined && previous !== next.get(key);
    });
    repositories = next;
    if (changed) refresh();
  });
  const live = useForgeLiveRefresh(kind, enabled, () => !result.loading() && !more.busy(), refresh);
  return {
    kind, data, refresh, interacted: live.interacted,
    loading: () => enabled() && result.loading(),
    pending: () => enabled() && result.loading() && !data(),
    retryMore: () => result()?.continuationFailed === true && !result.error(),
    loadingMore: more.busy,
    loadMore: () => void more(),
    reload() {
      if (!enabled() || result.loading() || more.busy()) return;
      invalidating = true;
      live.read();
      refresh();
    },
  };
}

export type ForgeList = ReturnType<typeof useForgeList>;
