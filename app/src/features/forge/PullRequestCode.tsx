import { computed, resource, signal, View, type JSX, type KeyEvent, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { nextFrame } from "../../lib/timers";
import { loadPullRequestDiff, loadPullRequestFilesViewed, pullRequestSetFilesViewed } from "../../store/forge";
import { settingsIn } from "../../store/session";
import type { FileViewedState, PullRequestFileView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Checkbox } from "../../ui/Checkbox";
import { IconButton } from "../../ui/IconButton";
import { Markdown } from "../../ui/Markdown";
import { Menu, MenuItem, MenuTrigger } from "../../ui/Menu";
import { PanelBar, PanelNote } from "../../ui/PanelBar";
import { fieldFocus } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { openWebLink } from "../thread/open";
import { tree, wrapLines, ignoreWhitespace } from "../workbench/diff";
import { DiffFileList, fileSelectionRecord, patchFiles, useDiffFiles, type DiffNote, type FileSelection } from "../workbench/DiffFiles";
import { bindDiffCommands, diffLayout, diffOptions, DiffOptionsMenu, widePane } from "../workbench/DiffOptions";
import { isTestPath } from "./diffLines";
import type { PullRequestReview } from "./PullRequestReview";
import { ReviewThread } from "./ReviewTimeline";
import { ReviewInput } from "./ReviewFields";
import { reviewEditorDraft, updateReviewDraft } from "./reviewDrafts";
import { locateGuide, type GuideJump } from "./guide/position";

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

type CodeProps = {
  patch: string; envId: string; review: PullRequestReview; active: boolean; width: number; bottomInset?: number;
  head?: string; canResolve?: boolean; jump?: GuideJump;
};

function useViewed(props: CodeProps, paths: () => string[]) {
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
  watch(() => props.head, () => { local.set(new Map()); last.set(null); });
  const change = task(async (path: string, shift: boolean) => {
    if (!props.review.writable()) return;
    const order = paths();
    const index = order.indexOf(path);
    const anchor = order.indexOf(last() ?? "");
    const viewing = state(path) !== "viewed";
    const chosen = shift && anchor >= 0 && index >= 0 ? order.slice(Math.min(anchor, index), Math.max(anchor, index) + 1) : [path];
    last.set(path);
    const previous = local();
    local.set(new Map([...previous, ...chosen.map((name) => [name, viewing ? "viewed" : "unviewed"] as const)]));
    const ok = await props.review.write((target, head) => pullRequestSetFilesViewed(target, head,
      { files: chosen.map((path) => ({ path, viewed: viewing })) }), "none");
    if (!ok) {
      local.set(previous);
      data.refetch();
    }
  });
  return { data, state, change };
}

function GuideAnchor(props: { pending: boolean }) {
  let anchor: ViewRef | undefined;
  watch(() => props.pending, () => nextFrame(() => anchor?.reveal({ vertical: "center", animated: false })));
  return <View ref={(ref) => { anchor = ref; }} />;
}

export function PullRequestCode(props: CodeProps) {
  const hideTests = signal(false);
  const scope = signal<string | null>(null);
  const commits = computed(() => (props.review.activityValue()?.commits ?? []).slice()
    .sort((a, b) => Date.parse(b.committedAt) - Date.parse(a.committedAt)));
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
  const allFiles = computed(() => patchFiles(scope() ? scopedPatch() : props.patch));
  const files = computed(() => {
    if (!hideTests()) return allFiles();
    const target = jump()?.path;
    return allFiles().filter(({ path }) => path === target || !isTestPath(path));
  });
  const viewed = useViewed(props, () => files().map((file) => file.path));
  type Folds = { all?: boolean; paths: Map<string, boolean> };
  const folds = signal<Folds>({ paths: new Map() });
  watch(() => [props.head, scope()], () => folds.set({ paths: new Map() }));
  const setFold = (path: string, closed: boolean) => folds.update((current) => ({ ...current, paths: new Map(current.paths).set(path, closed) }));
  const view = useDiffFiles(files, {
    place: () => JSON.stringify(["pr", props.review.scope(), scope()]),
    closed: (file) => folds().paths.get(file.path) ?? folds().all ?? viewed.state(file.path) === "viewed",
    set: setFold,
  });
  const located = computed(() => {
    const target = jump();
    return target ? locateGuide(files(), target) : undefined;
  });
  const loading = computed(() => viewed.data.state() === "pending" || props.review.activity.state() === "pending");
  watch(computed(() => {
    const target = located();
    return view.list() && (target?.range || !loading()) ? target : undefined;
  }), (target) => { if (target) view.reveal(target.path); });
  const shift = signal(false);
  const modifiers = (event: KeyEvent) => shift.set(event.modifiers.shift);
  const anchor = signal<FileSelection | null>(null);
  const sourceLine = (selection: FileSelection) => ({
    line: selection.end, startLine: selection.start === selection.end ? undefined : selection.start,
  });
  const draft = reviewEditorDraft(props.review.scope, () => {
    const current = anchor();
    const { line, startLine } = current ? sourceLine(current) : {};
    return JSON.stringify(["line", props.head, current?.path, current?.side, line, startLine]);
  });
  const body = () => draft() ?? "";
  watch(() => [props.patch, scope()], () => anchor.set(null));
  const discussions = computed(() => new Map(props.review.activityValue()?.threads.map(thread => [thread.id, thread])));
  const notes = computed(() => {
    const byPath = new Map<string, DiffNote[]>();
    const append = (path: string, note: DiffNote) => {
      const list = byPath.get(path);
      if (list) list.push(note);
      else byPath.set(path, [note]);
    };
    const place = located();
    if (place?.range) append(place.path, {
      id: "guide-location", side: place.range.side, line: place.range.start, content: () => <GuideAnchor pending={loading()} />,
    });
    if (!scope()) {
      for (const thread of props.review.activityValue()?.threads ?? []) {
        if (thread.line == null || thread.outdated) continue;
        append(thread.path, { id: thread.id, side: thread.side === "left" ? "old" : "new", line: thread.line,
          content: () => <View class="px-3 py-1.5"><ReviewThread thread={discussions().get(thread.id) ?? thread}
            review={props.review} canResolve={props.canResolve === true} inline /></View> });
      }
      for (const note of props.review.draft().lines) {
        if (note.head !== props.head) continue;
        append(note.path, { id: note.id, side: note.side ?? "new", line: note.line, content: () => <PendingNote body={note.body}
          remove={() => updateReviewDraft(props.review.scope(), (value) => ({ ...value, lines: value.lines.filter(({ id }) => id !== note.id) }))} /> });
      }
    }
    const current = anchor();
    if (current) append(current.path, { id: "review-editor", side: current.side, line: current.end, content: editor });
    return byPath;
  });
  const clear = () => { draft.set(null); anchor.set(null); };
  const add = () => {
    const current = anchor();
    const head = props.head;
    const text = body().trim();
    if (!current || !head || !text || scope() || !props.review.writable()) return;
    const { path, side } = current;
    const { line, startLine } = sourceLine(current);
    const id = JSON.stringify([path, side, line, startLine, Date.now(), props.review.draft().lines.length]);
    updateReviewDraft(props.review.scope(), (value) => ({ ...value, lines: [...value.lines, { id, head, path, line, startLine, side, body: text }] }));
    clear();
  };
  const ask = () => {
    const current = anchor();
    const send = props.review.ask;
    const file = files().find((entry) => entry.path === current?.path);
    const record = fileSelectionRecord(file, current);
    if (!current || !send || !record) return;
    send(body().trim(), record);
    clear();
  };
  function editor() {
    return <View class="px-3 py-1.5">
      <View class={`gap-1.5 rounded-(--radius-box) border border-line-2 bg-raised p-2 ${fieldFocus}`} testID="pr-line-editor">
        <ReviewInput bare autoFocus value={body()} label={t("review.leaveComment")} testID="pr-line-comment" onEdit={draft.set} submit={add} />
        <View class="flex-row flex-wrap items-center gap-1">
          <If when={props.review.ask}><Button size="small" icon="chat" label={t("review.askAboutLines")} testID="pr-ask-lines" onPress={ask} /></If>
          <View class="flex-1" />
          <Button size="small" label={t("common.cancel")} onPress={clear} />
          <If when={!scope() && props.review.permission()}><Button size="small" variant="solid" label={t("review.addToReview")}
            disabled={!props.review.writable() || !body().trim()} testID="pr-add-review-line" onPress={add} /></If>
        </View>
      </View>
    </View>;
  }
  const changeViewed = (path: string) => {
    const paths = new Map(folds().paths);
    paths.delete(path);
    folds.update((current) => ({ ...current, paths }));
    void viewed.change(path, shift());
  };
  const checkbox = (path: string): JSX.Element => <If when={viewed.data()?.value}>
    <View class="shrink-0 pl-1" onMouseMove={(event) => shift.set(event.modifiers.shift)}
      onTouchStart={(event) => { if (event.modifiers) shift.set(event.modifiers.shift); }}>
      <Checkbox checked={viewed.state(path) === "viewed"} disabled={viewed.change.busy() || !props.review.writable()}
        label={viewed.state(path) === "dismissed" ? t("review.fileChanged") : t("review.viewed")}
        testID="pr-file-viewed" onChange={() => changeViewed(path)} />
    </View>
  </If>;
  const narrow = () => props.width < widePane;
  const envId = () => props.envId;
  const { mode, commands: layout } = diffLayout(envId, narrow, () => false);
  const { items, tree: treeCommand } = diffOptions({
    envId, empty: () => !files().length, allClosed: view.allClosed, closeAll: (all) => folds.set({ all, paths: new Map() }),
  });
  const options = [...items, {
    id: "pr-hide-tests", label: () => t("review.hideTests"), selected: () => hideTests(), run: () => hideTests.update((value) => !value),
  }];
  bindDiffCommands([...layout, ...options], () => props.active);
  const canComment = () => props.review.permission() || props.review.ask !== undefined;
  const viewedTotal = () => files().filter(({ path }) => viewed.state(path) === "viewed").length;
  return <View class="min-h-0 min-w-0 flex-1" onKeyDown={modifiers} onKeyUp={modifiers}>
    <PanelBar>
      <If when={commits().length} else={<View class="pl-1"><Txt size="small" tone="3">{t("review.allCommits")}</Txt></View>}>
        <Menu label={t("review.commitScope")} trigger={<MenuTrigger variant="toolbar"
          label={scope()?.slice(0, 7) ?? t("review.allCommits")} testID="pr-commit-scope" />}>
          <MenuItem label={t("review.allCommits")} checkable checked={!scope()} onSelect={() => scope.set(null)} />
          <Each of={commits()} key={(commit) => commit.sha}>
            {(commit) => <MenuItem label={commit().title} trailing={<Txt size="code" tone="3">{commit().sha.slice(0, 7)}</Txt>} checkable checked={scope() === commit().sha}
              onSelect={() => scope.set(commit().sha)} />}
          </Each>
        </Menu>
      </If>
      <View class="min-w-0 flex-1" />
      <If when={viewed.data()?.value && files().length}>
        <View class="pr-1"><Txt tone="3" size="small" tabular>{t("review.viewedCount", { count: viewedTotal(), total: files().length })}</Txt></View>
      </If>
      <DiffOptionsMenu layout={layout} items={options} />
      <IconButton size={24} iconSize={14} icon="file-tree" label={treeCommand.label()} selected={tree().tree && files().length > 0}
        disabled={!files().length} testID="pr-code-files" onPress={treeCommand.run} />
    </PanelBar>
    <If when={jump()}>
      {(place) => <View class="shrink-0 border-b border-line-1 px-3 py-1">
        <Txt size="small" lines={1} tone={located() ? "3" : "warning"} testID="pr-guide-location">
          {located() ? [place().path, place().range?.start].filter(Boolean).join(":") : t("guide.missing")}
        </Txt>
      </View>}
    </If>
    <If when={files().length} else={<PanelNote centered text={scoped.loading() ? t("pr.loading") : t("pr.noChanges")}>
      <If when={scope() && scoped.error()}>
        <View class="pt-2"><Button size="small" variant="outline" label={t("forge.retry")} onPress={() => scoped.refetch()} /></View>
      </If>
    </PanelNote>}>
      <DiffFileList testID="pr-changes" state={view} split={mode() === "split"} wrap={wrapLines(props.envId)} ignoreWhitespace={ignoreWhitespace(props.envId)}
        colorScheme={settingsIn(props.envId).diff.colorScheme} selection={anchor()} bottomInset={props.bottomInset}
        onSelection={(range) => { if (canComment()) anchor.set(range); }} addLabel={canComment() ? t("review.addLineComment") : undefined}
        notes={(path) => notes().get(path) ?? []} trailing={(file) => checkbox(file.path)}
        tree={{ shown: tree().tree, overlay: narrow(), toggle: treeCommand.run }} />
    </If>
  </View>;
}

function PendingNote(props: { body: string; remove: () => void }) {
  return <View class="px-3 py-1.5" testID="pr-pending-comment">
    <View class="group gap-0.5 rounded-(--radius-box) border border-line-1 bg-raised px-2.5 py-1.5">
      <View class="h-6 flex-row items-center">
        <Txt tone="3" size="small" grow>{t("review.pendingComment")}</Txt>
        <View class="opacity-0 group-hover:opacity-100 focus-within:opacity-100">
          <IconButton size={20} iconSize={14} icon="trash" label={t("review.removeDraft")} onPress={props.remove} />
        </View>
      </View>
      <Markdown text={props.body} size="small" onLinkPress={openWebLink} />
    </View>
  </View>;
}
