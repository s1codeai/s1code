import { Canvas, computed, List, locale, signal, token, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { Chevron, layoutNext } from "../../ui/motion";
import { latest, watch } from "../../lib/reactive";
import { copyText } from "../../shared/feedback";
import { failureText } from "../../shared/failures";
import { openWorkbench } from "../../shared/panes";
import { currentThread } from "../../store/selection";
import { allThreadsOf, isOnline, isScratchThread, rootOf, threadKey } from "../../store/session";
import type { FailureCode, GitCommitView, GitDiffView, GitHistoryCommitView, GitHistoryRefKind, GitHistorySync, GitHistoryView, HistoryRowView, ThreadView } from "../../store/types";
import { gitDiff, gitHistory } from "../../store/workbench";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import type { IconName } from "../../ui/icons";
import { InteractiveHoverCard } from "../../ui/InteractiveHoverCard";
import { PanelBar, PanelNote } from "../../ui/PanelBar";
import { Pressable } from "../../ui/Pressable";
import { HintText, Tip } from "../../ui/Tip";
import { VirtualRows } from "../../ui/VirtualRows";
import { Txt } from "../../ui/Txt";
import { hoverWidth, isNarrow } from "../../ui/layout";
import { DiffCounts } from "../../shared/DiffCounts";
import { prState, pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { baseName } from "../thread/paths";
import { commit, requestDiffScope } from "./diff";
import { gitInfoRevision } from "./git";

const colors = ["chart-1", "chart-4", "chart-2", "chart-3"] as const;
const refIcons: Record<GitHistoryRefKind, IconName> = { branch: "branch", remote: "cloud", tag: "pin" };
const syncIcons: Record<GitHistorySync, IconName> = { incoming: "arrow-down", outgoing: "arrow-up" };
const laneColor = (index: number) => token(colors[index % colors.length] ?? colors[0]);
const laneX = (column: number, step: number) => 11 + column * step;
const laneWidth = (columns: number, step: number) => laneX(columns - 1, step) + 8;
const rowHeight = () => isNarrow() ? 32 : 24;
const laneStroke = 1;
const badgeClass = "min-w-0 max-w-full shrink flex-row items-center gap-1 overflow-hidden rounded-full border border-line-1 px-1.5";

function Graph(props: { row: HistoryRowView; step: number; columns: number; open?: boolean; head?: boolean }) {
  return (
    <Canvas
      class="shrink-0 self-stretch"
      style={{ width: laneWidth(props.columns, props.step) }}
      draw={(cx, size) => {
        const x = (column: number) => laneX(column, props.step);
        const middle = size.height / 2;
        cx.lineWidth = laneStroke;
        for (const edge of props.row.edges) {
          const start = edge.kind === "outgoing" ? middle : 0;
          const end = edge.kind === "incoming" ? middle : size.height;
          const from = x(edge.from);
          const to = x(edge.to);
          const bend = (end - start) * 0.65;
          cx.strokeStyle = laneColor(edge.color);
          cx.beginPath();
          cx.moveTo(from, start);
          if (from === to) cx.lineTo(to, end);
          else cx.bezierCurveTo(from, start + bend, to, end - bend, to, end);
          cx.stroke();
        }
        const color = laneColor(props.row.color);
        const merge = props.row.edges.filter((edge) => edge.kind === "outgoing").length > 1;
        let radius = merge ? 5.5 : 4.5;
        if (props.head) radius = 6;
        cx.beginPath();
        cx.arc(x(props.row.column), middle, radius, 0, 2 * Math.PI);
        cx.fillStyle = props.open ? token("background") : color;
        cx.fill();
        if (props.open) {
          cx.strokeStyle = color;
          cx.stroke();
        } else if (props.head || merge) {
          cx.beginPath();
          cx.arc(x(props.row.column), middle, props.head ? 3.5 : 2.5, 0, 2 * Math.PI);
          cx.fillStyle = token("background");
          cx.fill();
        }
      }}
    />
  );
}

function Badges(props: { item: GitHistoryCommitView; inline?: boolean }) {
  const count = () => props.item.refs.length + props.item.threads.length + props.item.pullRequests.length;
  const limit = () => props.inline ? 2 : count();
  const shownRefs = () => props.item.refs.slice(0, limit());
  const shownPRs = () => props.item.pullRequests.slice(0, Math.max(0, limit() - shownRefs().length));
  const shownThreads = () => props.item.threads.slice(0, Math.max(0, limit() - shownRefs().length - shownPRs().length));
  return (
    <View class="min-w-0 flex-row items-center gap-1" classList={{ "flex-wrap": !props.inline, "shrink-0 max-w-[45%]": props.inline }}>
      <Each of={shownRefs()} key={(ref) => `${ref.kind}:${ref.name}`}>
        {(ref) => (
          <View class={badgeClass}
            style={{ borderColor: ref().current ? laneColor(props.item.row.color) : undefined }}
            classList={{ "bg-focus/15": ref().current }}>
            <Icon name={refIcons[ref().kind]} size={14} tone={ref().current ? "1" : "3"} />
            <Txt size="kbd" tone={ref().current ? "1" : "2"} weight={ref().current ? "semibold" : "normal"} lines={props.inline ? 1 : undefined} shrink>{ref().name}</Txt>
          </View>
        )}
      </Each>
      <Each of={shownPRs()} key={(pr) => pr.number}>
        {(pr) => {
          const info = () => ({ state: pr().state, isDraft: pr().draft });
          return (
            <View class={badgeClass}>
              <Icon name={pullRequestIcon(info())} size={14} tone={pullRequestTone(info())} />
              <Txt size="kbd" tone={pullRequestTone(info())} lines={props.inline ? 1 : undefined} shrink>
                {t("history.prState", { number: pr().number, state: prState(info()) })}
              </Txt>
            </View>
          );
        }}
      </Each>
      <Each of={shownThreads()}>
        {(thread) => (
          <View class={badgeClass}>
            <Icon name={thread().worktree ? "folder" : "chat"} size={14} tone="3" />
            <Txt size="kbd" tone="2" lines={props.inline ? 1 : undefined} shrink>{thread().title}</Txt>
          </View>
        )}
      </Each>
      <If when={count() > limit()}>
        <Txt size="kbd" tone="3">{t("history.moreBadges", { count: count() - limit() })}</Txt>
      </If>
    </View>
  );
}

function CommitCard(props: { item: GitHistoryCommitView; subject: string; close: () => void; first: (button: ViewRef) => void }) {
  const expanded = signal(false);
  const info = () => props.item.commit;
  const body = () => {
    const message = props.item.message.trimStart();
    const separator = /\r?\n(?:[ \t]*\r?\n)+/.exec(message);
    return separator ? message.slice(separator.index + separator[0].length).trimEnd() : "";
  };
  return (
    <View class="gap-2 p-1.5" style={{ width: hoverWidth() }}>
      <View class="flex-row items-center gap-1">
        <View class="min-w-0 flex-1">
          <Pressable shape="row" label={t("history.commitDetails", { subject: props.subject })} buttonRef={props.first}
            expanded={expanded()} testID="history-reveal-message" onPress={() => expanded.set(!expanded())}>
            <View class="flex-row items-center gap-1.5 p-1">
              <HintText label={props.subject} detail={[info().short, info().author].join(" · ")} />
              <Chevron open={expanded()} size={12} tone="3" />
            </View>
          </Pressable>
        </View>
        <Button variant="ghost" icon="copy" label={t("history.copySha")} testID="history-copy-sha"
          onPress={() => { copyText(info().sha); props.close(); }} />
      </View>
      <If when={expanded()}>
        <View class="gap-2 border-t border-line-1 px-1.5 pb-1.5 pt-2" testID="history-message">
          <If when={body()}>{(text) => <Txt>{text()}</Txt>}</If>
          <Txt size="small" tone="3">
            {t("history.authorDate", {
              author: info().author,
              date: new Intl.DateTimeFormat(locale(), { dateStyle: "medium", timeStyle: "short" }).format(info().timeMs),
            })}
          </Txt>
          <Badges item={props.item} />
        </View>
      </If>
    </View>
  );
}

function CommitRow(props: { item: GitHistoryCommitView; step: number; columns: number; head: boolean; expanded: boolean; toggle: () => void }) {
  const info = () => props.item.commit;
  const subject = () => info().subject || t("history.noMessage");
  return (
    <View class="min-w-0 flex-row items-stretch pr-1.5 transition-colors duration-100"
      classList={{ "bg-surface-3": props.expanded, "hover:bg-surface-2 active:bg-surface-3": !props.expanded }}>
      <Graph row={props.item.row} step={props.step} columns={props.columns} head={props.head} />
      <InteractiveHoverCard
        label={t("history.commitDetails", { subject: subject() })}
        testID={`history-commit-${info().short}`}
        cardID="history-commit-card"
        delay={320}
        placement="left"
        align="start"
        hover={!props.expanded}
        triggerClass="min-w-0 rounded-(--radius-glyph) ring-inset"
        onPointerPress={props.toggle}
        trigger={
          <View class="min-w-0 flex-row items-center gap-1.5 px-1.5" style={{ height: rowHeight() }}>
            <Txt lines={1} shrink weight={props.head ? "semibold" : "normal"}>{subject()}</Txt>
            <Txt size="small" tone="4" lines={1} grow>{info().author}</Txt>
            <If when={props.item.sync}>
              {(sync) => <Icon name={syncIcons[sync()]} size={14} tone={sync() === "outgoing" ? "success" : "3"} />}
            </If>
            <If when={props.item.refs.length + props.item.threads.length + props.item.pullRequests.length > 0}>
              <Badges item={props.item} inline />
            </If>
          </View>
        }
      >
        {(close, first) => <CommitCard item={props.item} subject={subject()} close={close} first={first} />}
      </InteractiveHoverCard>
      <View class="shrink-0 justify-center">
        <IconButton
          icon="chevron-right"
          turned={props.expanded}
          label={props.expanded ? t("history.collapseFiles", { subject: subject() }) : t("history.expandFiles", { subject: subject() })}
          tooltip={<Tip label={props.expanded ? t("history.hideFiles") : t("history.showFiles")} />}
          testID={`history-expand-${info().short}`}
          size={24}
          iconSize={14}
          onPress={() => {
            layoutNext();
            props.toggle();
          }}
        />
      </View>
    </View>
  );
}

function ChangedFiles(props: { row: HistoryRowView; step: number; columns: number; loaded: GitDiffView | null; open: (path: string) => void }) {
  return (
    <View class="flex-row items-stretch bg-surface-1">
      <Canvas class="shrink-0 self-stretch" style={{ width: laneWidth(props.columns, props.step) }} draw={(cx, size) => {
        cx.lineWidth = laneStroke;
        for (const [column, color] of props.row.bottom.entries()) {
          const x = laneX(column, props.step);
          cx.strokeStyle = laneColor(color);
          cx.beginPath();
          cx.moveTo(x, 0);
          cx.lineTo(x, size.height);
          cx.stroke();
        }
      }} />
      <View class="min-w-0 flex-1 gap-0.5 pb-1 pr-2">
        <If when={props.loaded} else={<PanelNote text={t("history.loadingFiles")} />}>
          {(view) => (
            <If when={view().error} else={
              <If when={view().files.length > 0} else={<PanelNote text={t("history.noChangedFiles")} />}>
                <VirtualRows each={view().files} keyExtractor={(file) => file.path} estimatedItemSize={28} contentClass="gap-0.5">
                  {(file) => (
                    <Pressable shape="row" label={file().path} testID={`history-file-${file().path}`} onPress={() => props.open(file().path)}>
                      <View class="min-h-7 min-w-0 flex-row items-center gap-1.5 px-1.5">
                        <Icon name="file" size={14} tone="3" />
                        <Txt size="small" lines={1} shrink>{baseName(file().path)}</Txt>
                        <Txt size="kbd" lines={1} tone="4" grow>{file().path.slice(0, -baseName(file().path).length)}</Txt>
                        <DiffCounts added={file().additions} removed={file().deletions} />
                      </View>
                    </Pressable>
                  )}
                </VirtualRows>
              </If>
            }>
              {(code) => <PanelNote text={failureText(code())} />}
            </If>
          )}
        </If>
      </View>
    </View>
  );
}

type Expansion = { id: string; commit: GitCommitView | null };
const dirty = { id: "uncommitted", commit: null };

function historyKey(thread: ThreadView) {
  const peers = allThreadsOf(thread);
  return JSON.stringify([
    threadKey(thread), rootOf(thread), thread.worktreeRemoved, thread.worktreeSetup, thread.gitStatus, gitInfoRevision(),
    peers.map((peer) => [peer.threadId, peer.title, peer.archived, peer.branch, peer.worktreePath, peer.worktreeRemoved, peer.pullRequests]),
  ]);
}

export function HistoryPanel(props: { active: boolean }) {
  const page = signal<GitHistoryView | null>(null);
  const loading = signal(false);
  const error = signal<FailureCode | null>(null);
  const expanded = signal<Expansion | null>(null);
  const files = signal<GitDiffView | null>(null);
  const pageToken = latest();
  const fileToken = latest();
  const online = () => {
    const thread = currentThread();
    return !!thread && isOnline(thread.envId);
  };
  let lastKey = "";
  let owner = "";

  function load(more = false) {
    const thread = currentThread();
    if (!thread || !online() || isScratchThread(thread)) return;
    const prior = page();
    if (more && (loading() || !prior?.next)) return;
    const fresh = pageToken();
    loading.set(true);
    error.set(null);
    void gitHistory(thread, more ? prior?.next ?? null : null, more ? prior?.continuation ?? null : null)
      .then((next) => {
        if (!fresh()) return;
        if (next.error) {
          error.set(next.error);
          return;
        }
        if (more && prior && !next.reset) {
          page.set({ ...next, uncommitted: prior.uncommitted, commits: [...prior.commits, ...next.commits] });
        } else {
          page.set(next);
          const selection = expanded();
          if (selection && (selection.commit
            ? !next.commits.some((item) => item.commit.sha === selection.id)
            : !next.uncommitted)) expanded.set(null);
        }
        const selection = expanded();
        if (selection && (selection.id === dirty.id || !files())) loadFiles(selection);
      })
      .catch(() => { if (fresh()) error.set("internal"); })
      .finally(() => { if (fresh()) loading.set(false); });
  }

  watch(() => {
    const thread = currentThread();
    return thread && online() && !isScratchThread(thread) ? { owner: threadKey(thread), key: historyKey(thread) } : null;
  }, (next) => {
    if (!next) {
      lastKey = "";
      pageToken();
      fileToken();
      loading.set(false);
      return;
    }
    if (next.key === lastKey) return;
    lastKey = next.key;
    if (next.owner !== owner) {
      owner = next.owner;
      page.set(null);
      expanded.set(null);
      fileToken();
    }
    load();
  });

  function loadFiles(selection: Expansion) {
    const thread = currentThread();
    if (!thread || !online()) return;
    const fresh = fileToken();
    files.set(null);
    void gitDiff(thread, { scope: selection.commit ? "commit" : "uncommitted", commit: selection.commit?.sha, ignoreWhitespace: false, statOnly: true })
      .then((result) => { if (fresh()) files.set(result); })
      .catch(() => { if (fresh()) files.set({ patch: "", files: [], truncated: false, error: "internal" }); });
  }

  function toggle(selection: Expansion) {
    if (expanded()?.id === selection.id) {
      expanded.set(null);
      fileToken();
      return;
    }
    expanded.set(selection);
    loadFiles(selection);
  }

  function openDiff(selection: Expansion, path: string) {
    commit.set(selection.commit);
    requestDiffScope(selection.commit ? "commit" : "uncommitted");
    openWorkbench("changes", path);
  }

  const columns = computed(() => (page()?.commits ?? []).reduce((max, item) => Math.max(max, item.row.columns), page()?.uncommitted?.columns ?? 1));
  const step = computed(() => 11 * Math.min(1, 8 / columns()));

  function stateText() {
    const failure = error();
    if (failure) return failureText(failure);
    if (loading() || (!page() && !isScratchThread(currentThread()))) return t("history.loading");
    return t("history.notRepository");
  }

  return (
    <View testID="history-panel" class="min-h-0 flex-1" classList={{ hidden: !props.active }}>
      <PanelBar testID="history-toolbar">
        <Icon name="branch" size={14} tone="3" />
        <Txt weight="medium" lines={1} grow>{page()?.branch ?? (page()?.head ? t("envbar.detached") : t("workbench.history"))}</Txt>
        <If when={page()?.behind}>
          {(count) => (
            <View testID="history-incoming" class="shrink-0 flex-row items-center gap-0.5">
              <Icon name="arrow-down" size={14} tone="3" />
              <Txt size="kbd" tone="3">{t("history.incoming", { count: count() })}</Txt>
            </View>
          )}
        </If>
        <If when={page()?.ahead}>
          {(count) => (
            <View testID="history-outgoing" class="shrink-0 flex-row items-center gap-0.5">
              <Icon name="arrow-up" size={14} tone="success" />
              <Txt size="kbd" tone="success">{t("history.outgoing", { count: count() })}</Txt>
            </View>
          )}
        </If>
        <IconButton icon="refresh" size={24} iconSize={14} label={t("diff.refresh")} tip
          disabled={loading() || !online() || isScratchThread(currentThread())}
          onPress={() => load()} testID="history-refresh" />
      </PanelBar>
      <If when={online()} else={<PanelNote text={failureText("disconnected")} centered />}>
        <If when={page()?.repo} else={
          <PanelNote centered testID="history-state" text={stateText()} />
        }>
          <List
            testID="history-scroll"
            class="min-h-0 flex-1"
            contentClass="pb-2"
            estimatedItemSize={rowHeight()}
            each={page()?.commits ?? []}
            keyExtractor={(item) => item.commit.sha}
            onScroll={(event) => {
              const remaining = event.contentSize.height - event.offset.y - event.size.height;
              if (props.active && remaining < 120 && !error()) load(true);
            }}
            header={(
              <>
                <If when={page()?.uncommitted}>
                  {(row) => (
                    <>
                      <Pressable label={t("history.uncommitted", { count: page()?.dirtyFiles ?? 0 })} shape="band"
                        testID="history-uncommitted" selected={expanded()?.id === dirty.id} onPress={() => { layoutNext(); toggle(dirty); }}>
                        <View class="min-w-0 flex-row items-stretch border-b border-line-1 pr-2" style={{ height: rowHeight() }}>
                          <Graph row={row()} step={step()} columns={columns()} open />
                          <View class="min-w-0 flex-1 flex-row items-center justify-between gap-1.5 px-1.5">
                            <Txt lines={1} weight="medium" grow>{t("history.uncommitted", { count: page()?.dirtyFiles ?? 0 })}</Txt>
                            <Chevron open={expanded()?.id === dirty.id} size={14} tone="3" />
                          </View>
                        </View>
                      </Pressable>
                      <If when={expanded()?.id === dirty.id}>
                        <ChangedFiles row={row()} step={step()} columns={columns()} loaded={files()} open={(path) => openDiff(dirty, path)} />
                      </If>
                    </>
                  )}
                </If>
                <If when={page()?.commits.length === 0}>
                  <PanelNote text={t("history.empty")} centered testID="history-empty" />
                </If>
              </>
            )}
            footer={(
              <>
                <If when={error()}>
                  {(code) => <PanelNote text={failureText(code())} centered />}
                </If>
                <If when={page()?.next}>
                  <View class="items-center py-2">
                    <Button variant="ghost" label={t("history.loadMore")} busy={loading()} testID="history-load-more" onPress={() => load(true)} />
                  </View>
                </If>
                <If when={page()?.limited}>
                  <PanelNote text={t("history.limit")} centered />
                </If>
              </>
            )}
          >
            {(item) => {
              const selection = () => ({ id: item().commit.sha, commit: item().commit });
              const selected = () => expanded()?.id === selection().id;
              return (
                <>
                  <CommitRow item={item()} step={step()} columns={columns()} head={page()?.head === selection().id}
                    expanded={selected()} toggle={() => toggle(selection())} />
                  <If when={selected()}>
                    <ChangedFiles row={item().row} step={step()} columns={columns()} loaded={files()} open={(path) => openDiff(selection(), path)} />
                  </If>
                </>
              );
            }}
          </List>
        </If>
      </If>
    </View>
  );
}
