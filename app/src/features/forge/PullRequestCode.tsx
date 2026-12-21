import { computed, resource, Scroll, signal, View, type KeyEvent, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { nextFrame } from "../../lib/timers";
import { loadPullRequestDiff, loadPullRequestFilesViewed, pullRequestSetFilesViewed } from "../../store/forge";
import { settingsIn } from "../../store/session";
import type { FileViewedState, PullRequestFileView } from "../../store/types";
import { DiffCounts } from "../../shared/DiffCounts";
import { Checkbox } from "../../ui/Checkbox";
import { IconButton } from "../../ui/IconButton";
import { ResizeSplit } from "../../ui/ResizeSplit";
import { Button } from "../../ui/Button";
import { Markdown } from "../../ui/Markdown";
import { Menu, MenuItem, MenuTrigger } from "../../ui/Menu";
import { PatchView, type DiffAnnotation, type DiffFile, type DiffLineRange, type DiffViewRef } from "../../ui/PatchView";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { DiffFileTree } from "../workbench/DiffFileTree";
import { openWebLink } from "../thread/open";
import { diffChunkPath, diffLines, isTestPath, patchChunks } from "./diffLines";
import type { PullRequestReview } from "./PullRequestReview";
import { ReviewThread } from "./ReviewTimeline";
import { ReviewInput } from "./ReviewFields";
import { reviewEditorDraft, updateReviewDraft } from "./reviewDrafts";
import { locateGuide, type GuideJump } from "./guide/position";
import { scrollbarTheme } from "../../ui/scrollbar";

function commitPatch(file: PullRequestFileView) {
  const name = (prefix: string, path: string) => /["\\\n\t]/.test(path) ? JSON.stringify(`${prefix}/${path}`) : `${prefix}/${path}`;
  const old = name("a", file.previousPath ?? file.path);
  const next = name("b", file.path);
  const headers = [`diff --git ${old} ${next}`];
  if (file.previousPath) headers.push(`rename from ${file.previousPath}`, `rename to ${file.path}`);
  if (file.patch) headers.push(`--- ${file.status === "added" ? "/dev/null" : old}`,
    `+++ ${file.status === "removed" ? "/dev/null" : next}`, file.patch.replace(/\n$/, ""));
  return headers.join("\n") + "\n";
}

type CodeProps = { patch: string; envId: string; review: PullRequestReview; head?: string; canResolve?: boolean; jump?: GuideJump };
type Address = NonNullable<ReturnType<ReturnType<typeof diffLines>["range"]>> & { path: string; side: DiffLineRange["side"] };
type Anchor = { range: DiffLineRange; address: Address };

function useViewed(props: CodeProps, files: () => DiffFile[], view: () => DiffViewRef | null, scope: () => string | null) {
  const target = computed(() => {
    const key = props.review.activityKey();
    const target = props.review.target();
    return key && props.review.hasReviewData() ? { key, target, head: props.head } : null;
  });
  const data = resource(target, ({ target }) => loadPullRequestFilesViewed(target));
  const local = signal(new Map<string, FileViewedState>());
  const last = signal<string | null>(null);
  const server = computed(() => new Map(data()?.value?.files.map((file) => [file.path, file.state])));
  const state = (path: string) => local().get(path) ?? server().get(path);
  const revealed = new Set<string>();
  watch(() => props.head, () => { local.set(new Map()); last.set(null); revealed.clear(); });
  watch(scope, () => { last.set(null); revealed.clear(); });
  const reveal = (path: string, range?: DiffLineRange) => {
    const reader = view();
    if (!reader) return;
    revealed.add(path);
    reader.expandFile(path);
    if (range) reader.setSelectedLines(range);
    else reader.scrollToFile(path);
  };
  const foldViewed = (path: string) => !revealed.has(path) && state(path) === "viewed";
  watch(computed(() => ({ server: server(), files: files(), reader: view() })), ({ files, reader }) => {
    if (!reader) return;
    for (const { path } of files) if (foldViewed(path)) reader.collapseFile(path);
  });
  const change = task(async (path: string, shift: boolean) => {
    if (!props.review.writable()) return;
    const order = files().map((file) => file.path);
    const index = order.indexOf(path);
    const anchor = order.indexOf(last() ?? "");
    const viewing = state(path) !== "viewed";
    const paths = shift && anchor >= 0 && index >= 0 ? order.slice(Math.min(anchor, index), Math.max(anchor, index) + 1) : [path];
    last.set(path);
    const previous = local();
    const opened = paths.filter((name) => revealed.has(name));
    local.set(new Map([...previous, ...paths.map((name) => [name, viewing ? "viewed" : "unviewed"] as const)]));
    for (const name of paths) {
      revealed.delete(name);
      if (viewing) view()?.collapseFile(name);
      else view()?.expandFile(name);
    }
    const ok = await props.review.write((target, head) => pullRequestSetFilesViewed(target, head,
      { files: paths.map((path) => ({ path, viewed: viewing })) }));
    if (!ok) {
      local.set(previous);
      for (const name of opened) revealed.add(name);
      for (const name of paths) {
        if (foldViewed(name)) view()?.collapseFile(name);
        else view()?.expandFile(name);
      }
    }
    if (!ok) data.refetch();
  });
  watch(server, (states) => {
    if (local().size && !change.busy()) local.update((saved) => new Map([...saved].filter(([path, state]) => states.get(path) !== state)));
  });
  return { data, state, change, reveal };
}

function GuideAnchor(props: { pending: boolean }) {
  let anchor: ViewRef | undefined;
  watch(() => props.pending, () => nextFrame(() => anchor?.reveal({ vertical: "center", animated: false })));
  return <View ref={(ref) => { anchor = ref; }} />;
}

export function PullRequestCode(props: CodeProps) {
  const split = signal(false);
  const whitespace = signal(false);
  const hideTests = signal(false);
  const showFiles = signal(false);
  const treeWidth = signal(156);
  const wrap = signal(false);
  const folded = signal(false);
  const scope = signal<string | null>(null);
  const commits = computed(() => (props.review.activityValue()?.commits ?? []).slice()
    .sort((a, b) => Date.parse(b.committedAt) - Date.parse(a.committedAt)));
  const view = signal<DiffViewRef | null>(null);
  const scoped = resource(computed(() => {
    const target = props.review.target();
    const commit = scope();
    return commit ? { target, commit } : null;
  }), async ({ target, commit }, info) => {
    const files: PullRequestFileView[] = [];
    const seen = new Set<string>();
    let cursor: string | undefined;
    do {
      const reply = await loadPullRequestDiff(target, commit, cursor);
      const value = reply.value;
      if (!value) throw new Error("Commit diff unavailable");
      files.push(...value.files);
      cursor = value.nextCursor ?? undefined;
      if (cursor && seen.has(cursor)) throw new Error("Repeated commit diff cursor");
      if (cursor) seen.add(cursor);
    } while (cursor && !info.signal.aborted);
    return { commit, files };
  });
  const scopedPatch = () => {
    const value = scoped();
    return value && value.commit === scope() && !scoped.error() ? value.files.map(commitPatch).join("") : "";
  };
  const jump = () => scope() ? undefined : props.jump;
  const allChunks = computed(() => patchChunks(scope() ? scopedPatch() : props.patch));
  const chunks = computed(() => {
    if (!hideTests()) return allChunks();
    const target = jump()?.path;
    return allChunks().filter(chunk => {
      const path = diffChunkPath(chunk);
      return path === target || !isTestPath(path);
    });
  });
  const patch = computed(() => chunks().join(""));
  const files = resource(computed(() => {
    const reader = view();
    const current = patch();
    return reader && current.startsWith("diff --git ") ? { reader, current } : null;
  }), ({ reader }) => reader.files());
  const list = computed(() => patch() && !files.loading() && !files.error() ? files() ?? [] : []);
  const fileByPath = computed(() => {
    const positions = new Map<string, number>();
    list().forEach((file, index) => { if (!positions.has(file.path)) positions.set(file.path, index); });
    return positions;
  });
  const discussions = computed(() => new Map(props.review.activityValue()?.threads.map(thread => [thread.id, thread])));
  const index = computed(() => diffLines(chunks()));
  const located = computed(() => {
    const target = jump();
    return target ? locateGuide(list(), index(), target) : undefined;
  });
  const viewed = useViewed(props, list, view, scope);
  const pending = computed(() => viewed.data.state() === "pending" || props.review.activity.state() === "pending");
  watch(computed(() => {
    const target = located();
    return target?.range || !pending() ? target : undefined;
  }), (target) => {
    if (target) viewed.reveal(target.path, target.range);
  });
  const shift = signal(false);
  const modifiers = (event: KeyEvent) => shift.set(event.modifiers.shift);
  const anchor = signal<Anchor | null>(null);
  const draft = reviewEditorDraft(props.review.scope, () => JSON.stringify([
    "line", props.head, anchor()?.address.path, anchor()?.address.side, anchor()?.address.line, anchor()?.address.startLine,
  ]));
  const body = () => draft() ?? "";
  const select = (range: DiffLineRange | null) => {
    const location = range ? index().range(range) : undefined;
    const file = location ? list()[location.file] : undefined;
    if (!range || !location || !file) return;
    const address = { ...location, path: file.path, side: range.side };
    anchor.set({ range, address });
  };
  watch(patch, () => anchor.set(null));
  const selection = () => anchor();
  const notes = computed(() => {
    const rows: { annotation: DiffAnnotation; content: () => JSX.Element }[] = [];
    const append = (path: string, side: DiffLineRange["side"], source: number, id: string, content: () => JSX.Element) => {
      const file = fileByPath().get(path);
      if (file === undefined) return;
      const line = index().index(file, side, source);
      if (line !== undefined) rows.push({ annotation: { id, side, line }, content });
    };
    const range = located()?.range;
    if (range) rows.push({
      annotation: { id: "guide-location", side: range.side, line: range.start },
      content: () => <GuideAnchor pending={pending()} />,
    });
    if (!scope()) {
      for (const thread of props.review.activityValue()?.threads ?? []) {
        if (thread.line != null && !thread.outdated) append(thread.path, thread.side === "left" ? "old" : "new", thread.line,
          thread.id, () => <ReviewThread thread={discussions().get(thread.id) ?? thread}
            review={props.review} canResolve={props.canResolve === true} />);
      }
      for (const note of props.review.draft().lines) {
        if (note.head !== props.head) continue;
        append(note.path, note.side ?? "new", note.line, note.id, () => <View class="gap-1 rounded-(--radius-box) border border-line-1 bg-raised p-2">
          <Txt tone="3" size="small">{t("review.pendingComment")}</Txt>
          <Markdown text={note.body} size="small" onLinkPress={openWebLink} />
        </View>);
      }
    }
    if (selection()) {
      const current = selection();
      if (current) rows.push({ annotation: { id: "review-editor", side: current.range.side, line: current.range.end }, content: editor });
    }
    return rows;
  });
  const annotations = computed(() => notes().map(({ annotation }) => annotation));
  const clear = () => { draft.set(null); anchor.set(null); view()?.setSelectedLines(null); };
  const add = () => {
    const current = selection()?.address;
    const head = props.head;
    const text = body().trim();
    if (!current || !head || !text || scope() || !props.review.writable()) return;
    const { path, line, startLine, side } = current;
    const id = JSON.stringify([path, side, line, startLine, Date.now(), props.review.draft().lines.length]);
    updateReviewDraft(props.review.scope(), (draft) => ({ ...draft, lines: [...draft.lines, { id, head, path, line, startLine, side, body: text }] }));
    clear();
  };
  const addToAgent = async () => {
    const current = selection()?.address;
    const handoff = props.review.handoff;
    if (!current || !handoff) return;
    const snippet = await view()?.selectedText();
    const lines = current.startLine ? `${current.startLine}–${current.line}` : String(current.line);
    handoff([`${current.path}:${lines}`, snippet?.trim(), body().trim()].filter(Boolean).join("\n\n"));
    clear();
  };
  function editor() {
    return <View class="gap-1 rounded-(--radius-box) border border-line-1 bg-raised p-2" testID="pr-line-editor">
      <ReviewInput value={body()} label={t("review.leaveComment")} testID="pr-line-comment" onEdit={draft.set} />
      <View class="flex-row flex-wrap gap-1">
        <Button size="small" label={t("common.cancel")} onPress={clear} />
        <If when={props.review.handoff}><Button size="small" label={t("review.addToAgent")} onPress={() => void addToAgent()} /></If>
        <If when={!scope() && props.review.permission()}><Button size="small" variant="solid" label={t("review.addToReview")}
          disabled={!props.review.writable() || !body().trim()} testID="pr-add-review-line" onPress={add} /></If>
      </View>
    </View>;
  }
  const toggleViewed = (path: string) => void viewed.change(path, shift());
  const checkbox = (path: string) => <If when={viewed.data()?.value}>
    <View onMouseMove={(event) => shift.set(event.modifiers.shift)}
      onTouchStart={(event) => { if (event.modifiers) shift.set(event.modifiers.shift); }}>
      <Checkbox checked={viewed.state(path) === "viewed"} disabled={viewed.change.busy() || !props.review.writable()}
        label={viewed.state(path) === "dismissed" ? t("review.fileChanged") : t("review.viewed")}
        testID="pr-file-viewed" onChange={() => toggleViewed(path)} />

    </View>
  </If>;
  return <View class="@container min-h-0 min-w-0 flex-1" onKeyDown={modifiers} onKeyUp={modifiers}>
    <View class="shrink-0 flex-row flex-wrap items-center gap-1 border-b border-line-1 px-3 py-1">
      <If when={commits().length}>
        <Menu label={t("review.commitScope")} trigger={<MenuTrigger variant="control"
          label={scope()?.slice(0, 7) ?? t("review.allCommits")} testID="pr-commit-scope" />}>
          <MenuItem label={t("review.allCommits")} checkable checked={!scope()} onSelect={() => scope.set(null)} />
          <Each of={commits()} key={(commit) => commit.sha}>
            {(commit) => <MenuItem label={commit().title} trailing={<Txt size="code" tone="3">{commit().sha.slice(0, 7)}</Txt>} checkable checked={scope() === commit().sha}
              onSelect={() => scope.set(commit().sha)} />}
          </Each>
        </Menu>
      </If>
      <View class="min-w-0 flex-1" />
      <IconButton size={24} iconSize={14} icon="ignore-whitespace" label={t("diff.ignoreWhitespace")}
        checked={whitespace()} onPress={() => whitespace.update((value) => !value)} />
      <IconButton size={24} iconSize={14} icon={split() ? "diff-split" : "diff-stacked"} label={split() ? t("diff.stacked") : t("diff.split")}
        checked={split()} onPress={() => split.update((value) => !value)} />
      <IconButton size={24} iconSize={14} icon="wrap-lines" label={t("diff.wrap")} checked={wrap()} onPress={() => wrap.update((value) => !value)} />
      <IconButton size={24} iconSize={14} icon={folded() ? "expand-all" : "collapse-all"} label={folded() ? t("diff.expandAll") : t("diff.collapseAll")}
        onPress={() => {
          const collapse = !folded();
          folded.set(collapse);
          for (const { path } of list()) {
            if (collapse) view()?.collapseFile(path);
            else view()?.expandFile(path);
          }
        }} />
      <IconButton size={24} iconSize={14} icon="filter" label={t("review.hideTests")}
        checked={hideTests()} onPress={() => hideTests.update((value) => !value)} />
      <IconButton size={24} iconSize={14} icon="file-tree" label={t("workbench.files")} checked={showFiles()}
        testID="pr-code-files" onPress={() => showFiles.update((value) => !value)} />
      <If when={viewed.data()?.value}>
        <Txt tone="3" size="small" tabular>{t("review.viewedCount", {
          count: list().filter(({ path }) => viewed.state(path) === "viewed").length, total: list().length,
        })}</Txt>
      </If>
    </View>
    <If when={files.error() && (showFiles() || jump())}>
      <View class="shrink-0 flex-row items-center gap-1 px-3">
        <Txt size="small" tone="3">{t("pr.loadFailed")}</Txt>
        <Button size="small" label={t("forge.retry")} onPress={() => files.refetch()} />
      </View>
    </If>
    <If when={files.loading() || files.error() ? undefined : jump()}>
      {(jump) => <View class="shrink-0 px-4 py-1">
        <Txt size="small" lines={1} tone={located() ? "2" : "warning"} testID="pr-guide-location">
          {located() ? [jump().path, jump().range?.start].filter(Boolean).join(":") : t("guide.missing")}
        </Txt>
      </View>}
    </If>
    <ResizeSplit label={t("forge.resizeFileTree")}
      first={{ min: 145, body: () => <If when={patch().startsWith("diff --git ")} else={
        <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 flex-1" contentClass="px-4 py-3">
          <If when={scoped.error()} else={<Txt tone="3" size={patch() ? "code" : "small"}>
            {scoped.loading() ? t("pr.loading") : patch() || t("pr.noChanges")}
          </Txt>}>
            <Button size="small" label={t("forge.retry")} onPress={() => scoped.refetch()} />
          </If>
        </Scroll>
      }>
        <PatchView patch={patch()} layout={split() ? "split" : "unified"} colorScheme={settingsIn(props.envId).diff.colorScheme}
          softWrap={wrap()} ignoreWhitespace={whitespace()} viewRef={view.set} testID="pr-changes"
          onSelectionChange={(range) => { if (range && (props.review.permission() || props.review.handoff)) select(range); }}
          renderAddAnnotation={props.review.permission() || props.review.handoff ? (range) =>
            <Button size="small" icon="plus" label="" accessibilityLabel={t("review.pendingComment")} onPress={() => { view()?.setSelectedLines(range); select(range); }} /> : undefined}
          annotations={annotations()} renderAnnotation={(annotation) => notes().find((row) => row.annotation.id === annotation.id)?.content() ?? <></>}
          renderFileHeader={(file) => <View class="min-w-0 flex-row items-center gap-1 px-2">
            {checkbox(file.path)}
            <Pressable shape="fill" label={t("review.toggleFile", { path: file.path })} onPress={() => view()?.toggleFile(file.path)}>
              <Txt size="code" lines={1} grow shrink middle>{file.path}</Txt>
            </Pressable>
            <DiffCounts added={file.added} removed={file.deleted} />
          </View>} />
      </If> }}
      second={{ min: 110, size: treeWidth, visible: showFiles, onResize: treeWidth.set,
        body: () => <DiffFileTree files={list()} fill onPick={viewed.reveal} accessory={(file) => checkbox(file.path)} /> }} />
  </View>;
}
