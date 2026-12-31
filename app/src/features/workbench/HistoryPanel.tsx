import { computed, List, signal, View, type ListRef } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { sustained, watch } from "../../lib/reactive";
import { keptList } from "../../lib/scroll";
import { copyFeedback } from "../../shared/feedback";
import { failureText } from "../../shared/failures";
import { openWorkbench } from "../../shared/panes";
import { currentThread } from "../../store/selection";
import { allThreadsOf, isOnline, isScratchThread, rootOf, threadKey } from "../../store/session";
import type { FailureCode, GitDiffView, GitHistoryCommitView, GitHistoryView, ThreadView } from "../../store/types";
import { gitDiff, gitHistory } from "../../store/workbench";
import { Button } from "../../ui/Button";
import { DiffCounts } from "../../shared/DiffCounts";
import { Icon } from "../../ui/Icon";
import { PanelBar, PanelNote } from "../../ui/PanelBar";
import { Pressable } from "../../ui/Pressable";
import { RefreshButton } from "../../ui/RefreshButton";
import { SkeletonBar } from "../../ui/Skeleton";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { VirtualRows } from "../../ui/VirtualRows";
import { scrollbarTheme } from "../../ui/scrollbar";
import { commit, requestDiffScope } from "./diff";
import { gitInfoRevision } from "./git";
import { commitBody, commitDate, historyChips, historyInputs, type HistoryChip } from "./history";
import {
  Chip, CommitRow, DirtyRow, FileRow, graphWidth, GraphSkeleton, LaneRail, laneStep, LoadMoreRow, syncIcons, syncWords, type Lanes,
} from "./HistoryParts";

type Loaded = { view: GitHistoryView; at: number };

const keep = 12;
const narrowWidth = 480;
const results = signal(new Map<string, Loaded>());
const commitFiles = signal(new Map<string, GitDiffView>());
const generations = new Map<string, number>();

function begin(key: string) {
  const mine = (generations.get(key) ?? 0) + 1;
  generations.set(key, mine);
  return () => generations.get(key) === mine;
}

function bounded<T>(source: Map<string, T>, key: string, value: T, limit: number) {
  const next = new Map(source);
  next.delete(key);
  next.set(key, value);
  while (next.size > limit) next.delete(next.keys().next().value ?? key);
  return next;
}

function without<T>(source: Map<string, T>, key: string) {
  if (!source.has(key)) return source;
  const next = new Map(source);
  next.delete(key);
  return next;
}

function historyKey(thread: ThreadView) {
  return JSON.stringify([threadKey(thread), rootOf(thread), gitInfoRevision(), historyInputs(thread, allThreadsOf(thread))]);
}

function FailureLine(props: { code: FailureCode; testID: string; busy?: boolean; onRetry: () => void }) {
  return (
    <View testID={props.testID} class="flex-row items-center gap-2 py-2 pl-4 pr-2.5">
      <Txt size="small" tone="3" lines={1} grow shrink>{failureText(props.code)}</Txt>
      <Button variant="outline" label={t("history.retry")} testID={`${props.testID}-retry`} busy={props.busy} onPress={props.onRetry} />
    </View>
  );
}

function Sha(props: { sha: string; short: string }) {
  const feedback = copyFeedback();
  return (
    <Pressable shape="inline" label={t("history.copySha")} tooltip={<Tip label={t("history.copySha")} />} testID="history-copy-sha"
      onPress={() => feedback.copy(props.sha)}>
      <View class="-ml-1 h-5 flex-row items-center gap-1 px-1">
        <Txt size="code" tone="2">{props.short}</Txt>
        <Icon name={feedback.copied() ? "check" : "copy"} size={14} tone="4" />
      </View>
    </Pressable>
  );
}

function CommitFiles(props: { files: GitDiffView | null; failure: FailureCode | null; onRetry: () => void; onOpen: (path: string) => void }) {
  const added = () => (props.files?.files ?? []).reduce((sum, file) => sum + file.additions, 0);
  const removed = () => (props.files?.files ?? []).reduce((sum, file) => sum + file.deletions, 0);
  return (
    <View testID="history-files" class="-ml-3">
      <If when={props.files} else={
        <If when={props.failure} else={
          <View testID="history-files-skeleton" class="h-7 flex-row items-center gap-1.5 pl-3 pr-1.5" accessibilityElementsHidden>
            <SkeletonBar class="h-2.5 w-24" fill="soft" />
          </View>
        }>
          {(code) => <FailureLine code={code()} testID="history-files-failed" onRetry={props.onRetry} />}
        </If>
      }>
        {(loaded) => (
          <If when={!loaded().error} else={<FailureLine code={loaded().error ?? "internal"} testID="history-files-failed" onRetry={props.onRetry} />}>
            <View class="h-6 flex-row items-center gap-2 pl-3 pr-1.5">
              <Txt size="small" tone="3">{tn("history.fileCount", loaded().files.length)}</Txt>
              <If when={loaded().files.length > 0}>
                <DiffCounts added={added()} removed={removed()} compact />
              </If>
            </View>
            <VirtualRows each={loaded().files} keyExtractor={(file) => file.path} estimatedItemSize={28}>
              {(file) => <FileRow file={file()} onPress={() => props.onOpen(file().path)} />}
            </VirtualRows>
          </If>
        )}
      </If>
    </View>
  );
}

function CommitDetail(props: {
  item: GitHistoryCommitView; lanes: Lanes; chips: HistoryChip[]; files: GitDiffView | null; failure: FailureCode | null;
  onRetry: () => void; onOpen: (path: string) => void;
}) {
  const info = () => props.item.commit;
  const body = () => commitBody(props.item.message);
  return (
    <View testID="history-detail" class="min-w-0 flex-row items-stretch">
      <LaneRail row={props.item.row} lanes={props.lanes} />
      <View class="min-w-0 flex-1 gap-1.5 pb-2.5 pl-1 pt-1">
        <If when={body()}>
          {(text) => <View testID="history-message" class="pr-2"><Txt size="small" tone="2">{text()}</Txt></View>}
        </If>
        <View class="flex-row flex-wrap items-center gap-x-2.5 gap-y-1 pr-2">
          <Sha sha={info().sha} short={info().short} />
          <Txt size="small" tone="3" lines={1}>{info().author}</Txt>
          <Txt size="small" tone="3" lines={1}>{commitDate(info().timeMs)}</Txt>
          <If when={props.item.sync}>
            {(sync) => (
              <View testID={`history-sync-${sync()}`} class="flex-row items-center gap-0.5">
                <Icon name={syncIcons[sync()]} size={14} tone="3" />
                <Txt size="small" tone="2">{syncWords[sync()]()}</Txt>
              </View>
            )}
          </If>
        </View>
        <If when={props.chips.length > 0}>
          <View class="flex-row flex-wrap gap-1 pr-2">
            <Each of={props.chips}>{(chip) => <Chip chip={chip()} full />}</Each>
          </View>
        </If>
        <CommitFiles files={props.files} failure={props.failure} onRetry={props.onRetry} onOpen={props.onOpen} />
      </View>
    </View>
  );
}

function Sync(props: { ahead: number; behind: number }) {
  return (
    <View class="shrink-0 flex-row items-center gap-1.5 px-1" tooltip={<Tip label={t("history.syncTip", { incoming: props.behind, outgoing: props.ahead })} />}>
      <If when={props.behind > 0}>
        <View testID="history-incoming" class="flex-row items-center gap-0.5">
          <Icon name="arrow-down" size={14} tone="4" />
          <Txt size="small" tone="2" tabular>{props.behind}</Txt>
        </View>
      </If>
      <If when={props.ahead > 0}>
        <View testID="history-outgoing" class="flex-row items-center gap-0.5">
          <Icon name="arrow-up" size={14} tone="4" />
          <Txt size="small" tone="2" tabular>{props.ahead}</Txt>
        </View>
      </If>
    </View>
  );
}

export function HistoryPanel(props: { active: boolean }) {
  const failures = signal(new Map<string, FailureCode>());
  const busy = signal(new Set<string>());
  const more = signal<{ key: string; failure: FailureCode | null } | null>(null);
  const expanded = signal<{ key: string; sha: string } | null>(null);
  const fileFailures = signal(new Map<string, FailureCode>());
  const width = signal(Number.POSITIVE_INFINITY);
  const now = signal(Date.now());

  const thread = () => currentThread();
  const online = () => {
    const current = thread();
    return !!current && isOnline(current.envId);
  };
  const scratch = () => isScratchThread(thread());
  const owner = () => {
    const current = thread();
    return current && !isScratchThread(current) ? threadKey(current) : null;
  };
  const loaded = () => {
    const key = owner();
    return key ? results().get(key) ?? null : null;
  };
  const view = () => loaded()?.view ?? null;
  const failure = () => {
    const key = owner();
    return key ? failures().get(key) ?? null : null;
  };
  const refreshing = () => {
    const key = owner();
    return !!key && busy().has(key);
  };
  const loadingMore = () => more()?.key === owner() && more()?.failure === null;
  const skeleton = sustained(() => owner() !== null && !view() && !failure() && online(), 150);
  const narrow = () => width() < narrowWidth;

  function setBusy(key: string, on: boolean) {
    busy.update((current) => {
      const next = new Set(current);
      if (on) next.add(key);
      else next.delete(key);
      return next;
    });
  }

  function refresh() {
    const current = thread();
    if (!current || !online() || isScratchThread(current)) return;
    const key = threadKey(current);
    const count = results().get(key)?.view.commits.length ?? 0;
    const fresh = begin(key);
    begin(`${key}:more`);
    if (more()?.key === key) more.set(null);
    setBusy(key, true);
    void gitHistory(current, null, null, count)
      .then((next) => {
        if (!fresh()) return;
        if (next.error) {
          failures.update((map) => bounded(map, key, next.error ?? "internal", keep));
          return;
        }
        now.set(Date.now());
        results.update((map) => bounded(map, key, { view: next, at: Date.now() }, keep));
        failures.update((map) => without(map, key));
        const open = expanded();
        if (open?.key === key && !next.commits.some((item) => item.commit.sha === open.sha)) expanded.set(null);
      })
      .catch(() => { if (fresh()) failures.update((map) => bounded(map, key, "internal", keep)); })
      .finally(() => { if (fresh()) setBusy(key, false); });
  }

  function loadMore() {
    const current = thread();
    if (!current || !online() || isScratchThread(current)) return;
    const key = threadKey(current);
    const prior = results().get(key)?.view;
    if (!prior?.next || busy().has(key) || (more()?.key === key && more()?.failure === null)) return;
    const fresh = begin(`${key}:more`);
    more.set({ key, failure: null });
    void gitHistory(current, prior.next, prior.continuation, 0)
      .then((next) => {
        if (!fresh()) return;
        if (next.error) {
          more.set({ key, failure: next.error });
          return;
        }
        const base = results().get(key);
        if (!base) return;
        const merged = next.reset ? next : { ...next, uncommitted: base.view.uncommitted, dirtyFiles: base.view.dirtyFiles, commits: [...base.view.commits, ...next.commits] };
        results.update((map) => bounded(map, key, { view: merged, at: base.at }, keep));
        more.set(null);
      })
      .catch(() => { if (fresh()) more.set({ key, failure: "internal" }); });
  }

  let lastKey = "";
  watch(() => {
    if (!props.active) return undefined;
    const current = thread();
    return current && online() && !isScratchThread(current) ? historyKey(current) : null;
  }, (next) => {
    if (next === undefined) return;
    if (next === null) {
      lastKey = "";
      return;
    }
    if (next === lastKey) return;
    lastKey = next;
    refresh();
  });

  const fileKey = (key: string, sha: string) => `${key}\n${sha}`;

  function loadFiles(key: string, item: GitHistoryCommitView) {
    const current = thread();
    if (!current || !online() || threadKey(current) !== key) return;
    const id = fileKey(key, item.commit.sha);
    const fresh = begin(`files:${id}`);
    fileFailures.update((map) => without(map, id));
    void gitDiff(current, { scope: "commit", commit: item.commit.sha, ignoreWhitespace: false, statOnly: true })
      .then((result) => {
        if (!fresh()) return;
        if (result.error) fileFailures.update((map) => bounded(map, id, result.error ?? "internal", 64));
        else commitFiles.update((map) => bounded(map, id, result, 64));
      })
      .catch(() => { if (fresh()) fileFailures.update((map) => bounded(map, id, "internal", 64)); });
  }

  function toggle(item: GitHistoryCommitView) {
    const key = owner();
    if (!key) return;
    if (expanded()?.key === key && expanded()?.sha === item.commit.sha) {
      expanded.set(null);
      return;
    }
    expanded.set({ key, sha: item.commit.sha });
    if (!commitFiles().has(fileKey(key, item.commit.sha))) loadFiles(key, item);
  }

  function openFile(item: GitHistoryCommitView, path?: string) {
    commit.set(item.commit);
    requestDiffScope("commit");
    openWorkbench("changes", path);
  }

  function openUncommitted() {
    requestDiffScope("uncommitted");
    openWorkbench("changes");
  }

  const status = () => thread()?.gitStatus ?? null;
  const branch = () => status()?.branch ?? view()?.branch ?? null;
  const notRepository = () => scratch() || view()?.repo === false;
  const title = () => {
    const name = branch();
    if (name) return name;
    if (status()?.headSha ?? view()?.head) return t("envbar.detached");
    return notRepository() ? t("workbench.history") : thread()?.branch ?? "";
  };
  const ahead = () => status()?.ahead ?? view()?.ahead ?? 0;
  const behind = () => status()?.behind ?? view()?.behind ?? 0;
  const lanes = computed((): Lanes => {
    const page = view();
    const columns = (page?.commits ?? []).reduce((max, item) => Math.max(max, item.row.columns), page?.uncommitted?.columns ?? 1);
    return { columns, step: laneStep(columns) };
  });
  const headIndex = computed(() => {
    const page = view();
    return page?.head ? page.commits.findIndex((item) => item.commit.sha === page.head) : -1;
  });
  const staleSince = () => failure() && loaded() ? loaded()?.at ?? null : null;
  const list = signal<ListRef | null>(null);
  const { scrolled } = keptList(list, () => view() ? `history:${owner()}` : null, () => view()?.commits.map((item) => item.commit.sha) ?? []);
  const titles = computed(() => {
    const current = thread();
    return new Map(current ? allThreadsOf(current).map((peer) => [peer.threadId, peer.title]) : []);
  });
  const chipsOf = (item: GitHistoryCommitView) => historyChips(item, view()?.branch ?? branch(), (id) => titles().get(id));

  return (
    <View testID="history-panel" class="min-h-0 flex-1" classList={{ hidden: !props.active }}
      onLayout={(event) => width.set(event.bounds.size.width)}>
      <PanelBar testID="history-toolbar" lead="icon">
        <View class="size-6 shrink-0 items-center justify-center">
          <Icon name="branch" size={16} tone="3" />
        </View>
        <View class="min-w-0 flex-1" tooltip={<Tip label={t("history.currentBranch")} />}>
          <Txt testID="history-branch" weight="medium" lines={1} shrink>{title()}</Txt>
        </View>
        <If when={ahead() > 0 || behind() > 0}>
          <Sync ahead={ahead()} behind={behind()} />
        </If>
        <If when={!notRepository()}>
          <RefreshButton refreshing={refreshing()} staleSince={staleSince()} offline={!online()}
            label={t("diff.refresh")} testID="history-refresh" onPress={refresh} />
        </If>
      </PanelBar>
      <If when={view()} else={
        <If when={scratch()} else={
          <If when={failure()} else={
            <If when={online()} else={<PanelNote testID="history-state" text={failureText("disconnected")} />}>
              <If when={skeleton()}><GraphSkeleton /></If>
            </If>
          }>
            {(code) => <FailureLine code={code()} testID="history-failed" busy={refreshing()} onRetry={refresh} />}
          </If>
        }>
          <PanelNote testID="history-state" text={t("history.notRepository")} />
        </If>
      }>
        {(page) => (
          <If when={page().repo} else={<PanelNote testID="history-state" text={t("history.notRepository")} />}>
            <List scrollbar={scrollbarTheme}
              smoothWheel
              testID="history-scroll"
              class="min-h-0 flex-1"
              contentClass="px-2 pb-2"
              estimatedItemSize={28}
              each={page().commits}
              keyExtractor={(item) => item.commit.sha}
              ref={list.set}
              onScroll={(event) => {
                if (props.active) scrolled();
                const remaining = event.contentSize.height - event.offset.y - event.size.height;
                if (props.active && remaining < 120 && more()?.key !== owner()) loadMore();
              }}
              header={(
                <>
                  <If when={page().uncommitted}>
                    {(row) => <DirtyRow row={row()} lanes={lanes()} files={status()?.dirtyFiles ?? page().dirtyFiles} onPress={openUncommitted} />}
                  </If>
                  <If when={page().commits.length === 0 && !page().uncommitted}>
                    <PanelNote text={t("history.empty")} testID="history-empty" />
                  </If>
                </>
              )}
              footer={(
                <>
                  <If when={page().next}>
                    <LoadMoreRow lanes={lanes()} busy={loadingMore()} failure={more()?.key === owner() ? more()?.failure ?? null : null} onPress={loadMore} />
                  </If>
                  <If when={!page().next && page().commits.length > 0}>
                    <View class="pb-1 pr-3 pt-2.5" style={{ paddingLeft: graphWidth(lanes().columns, lanes().step) + 4 }}>
                      <Txt testID="history-end" size="small" tone="4">{page().limited ? t("history.limit") : t("history.beginning")}</Txt>
                    </View>
                  </If>
                </>
              )}
            >
              {(item, index) => {
                const key = () => owner() ?? "";
                const open = () => expanded()?.key === key() && expanded()?.sha === item().commit.sha;
                const id = () => fileKey(key(), item().commit.sha);
                return (
                  <>
                    <CommitRow item={item()} lanes={lanes()} head={page().head === item().commit.sha}
                      dirty={page().uncommitted && index() <= headIndex() ? page().uncommitted?.color ?? null : null}
                      chips={chipsOf(item())} keep={narrow() ? 1 : 2} narrow={narrow()} now={now()}
                      expanded={open()} onPress={() => toggle(item())} onOpen={() => openFile(item())} />
                    <If when={open()}>
                      <CommitDetail item={item()} lanes={lanes()} chips={chipsOf(item())}
                        files={commitFiles().get(id()) ?? null} failure={fileFailures().get(id()) ?? null}
                        onRetry={() => loadFiles(key(), item())} onOpen={(path) => openFile(item(), path)} />
                    </If>
                  </>
                );
              }}
            </List>
          </If>
        )}
      </If>
    </View>
  );
}
