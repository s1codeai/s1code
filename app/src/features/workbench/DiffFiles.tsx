import { computed, List, signal, View, type JSX, type ListRef } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { watch } from "../../lib/reactive";
import { dropScroll, keptList, keptView } from "../../lib/scroll";
import { pending } from "../../lib/timers";
import { CopyIconButton } from "../../shared/CopyButton";
import { DiffCounts } from "../../shared/DiffCounts";
import { control, corner } from "../../ui/control";
import { ControlRow } from "../../ui/ControlRow";
import { IconButton, MicroButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { PatchView, type DiffAnnotation, type DiffFile, type DiffLineRange, type DiffViewRef } from "../../ui/PatchView";
import { Pressable } from "../../ui/Pressable";
import { scrollbarTheme } from "../../ui/scrollbar";
import { SkeletonBar } from "../../ui/Skeleton";
import { rowHover } from "../../ui/styles";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import type { DiffColorScheme } from "../../store/types";
import { diffLines } from "../forge/diffLines";
import { baseName } from "../thread/paths";
import { fileMarks, DiffFileTree } from "./DiffFileTree";
import type { DiffTree } from "./DiffOptions";
import { diffSelection, type SelectionRecord } from "./selection";
import { diffChunkPath, hunkGaps, patchChunks, patchLineTotals } from "./patch";

export type PaneFile = Pick<DiffFile, "path" | "status" | "added" | "deleted"> & { patch: string; tooLarge?: boolean };
export type FileSelection = { path: string; side: DiffLineRange["side"]; start: number; end: number };
export type DiffNote = { id: string; side: DiffLineRange["side"]; line: number; content: () => JSX.Element };

const row = `${control[28].height} w-full min-w-0 flex-row items-center gap-1 pl-3 pr-3.5`;
const treeRail = 180;
const treeOverlay = 220;
const headerHeight = 28;
const lineHeight = 20;

function chunkStatus(chunk: string): DiffFile["status"] {
  const meta = chunk.split("\n@@", 1)[0] ?? "";
  if (/^new file mode |^--- \/dev\/null$/m.test(meta)) return "added";
  if (/^deleted file mode |^\+\+\+ \/dev\/null$/m.test(meta)) return "deleted";
  if (/^rename from /m.test(meta)) return "renamed";
  return /^copy from /m.test(meta) ? "copied" : "modified";
}

export function patchFiles(patch: string): PaneFile[] {
  return patchChunks(patch).filter((chunk) => chunk.startsWith("diff --git ")).map((chunk) => {
    const { added, removed } = patchLineTotals(chunk);
    return { path: diffChunkPath(chunk), patch: chunk, status: chunkStatus(chunk), added, deleted: removed };
  });
}

export function fileSelectionRecord(file: PaneFile | undefined, range: FileSelection | null): SelectionRecord | null {
  if (!file?.patch || !range) return null;
  const index = diffLines([file.patch]);
  const { side } = range;
  const start = index.index(0, side, range.start);
  const end = index.index(0, side, range.end);
  return start === undefined || end === undefined ? null : diffSelection(file.patch)([file.path], { side, start, end });
}

function estimatedHeight(patch: string) {
  const start = patch.indexOf("\n@@ ");
  let lines = 0;
  for (let at = patch.indexOf("\n", start + 1); at >= 0; at = patch.indexOf("\n", at + 1)) lines += 1;
  return Math.max(1, lines) * lineHeight;
}

const rowKey = (entry: FileRow) => `${entry.kind}:${entry.file.path}`;

export function keepUnchanged(next: PaneFile[], last: PaneFile[] | undefined): PaneFile[] {
  if (!last?.length) return next;
  const before = new Map(last.map((file) => [file.path, file]));
  return next.map((file) => {
    const old = before.get(file.path);
    return old && old.patch === file.patch && old.status === file.status && old.added === file.added
      && old.deleted === file.deleted && old.tooLarge === file.tooLarge ? old : file;
  });
}

type FileRow = { file: PaneFile; kind: "header" | "body" };
const fileRows = new WeakMap<PaneFile, { header: FileRow; body: FileRow }>();

function rowsOf(file: PaneFile) {
  let made = fileRows.get(file);
  if (!made) fileRows.set(file, made = { header: { file, kind: "header" }, body: { file, kind: "body" } });
  return made;
}

const hasBody = (file: PaneFile) => file.tooLarge === true || file.patch.includes("\n@@ ");

export function useDiffFiles(files: () => PaneFile[], fold: {
  place: () => string | null;
  closed: (file: PaneFile, index: number) => boolean;
  set: (path: string, closed: boolean) => void;
}) {
  const list = signal<ListRef | null>(null);
  const viewportHeight = signal(640);
  const reveal = pending();
  const closed = computed(() => new Set(files().flatMap((file, index) => !hasBody(file) || fold.closed(file, index) ? [file.path] : [])));
  const rows = computed(() => files().flatMap((file) => {
    const { header, body } = rowsOf(file);
    return closed().has(file.path) ? [header] : [header, body];
  }));
  const kept = keptList(list, fold.place, () => rows().map(rowKey));
  const filePlace = (path: string) => JSON.stringify([fold.place(), path]);
  const sticky = computed(() => rows().flatMap((entry, index) => entry.kind === "header" ? [index] : []));
  const countWidth = computed(() => files().reduce((width, file) =>
    Math.max(width, 8 * (1 + String(Math.max(file.added, file.deleted)).length)), 32));
  return {
    files, rows, sticky, countWidth, list, viewportHeight, scrolled: kept.scrolled, filePlace, place: fold.place,
    closed: (path: string) => closed().has(path),
    allClosed: () => files().length > 0 && closed().size === files().length,
    toggle: (path: string) => fold.set(path, !closed().has(path)),
    reveal(path: string) {
      fold.set(path, false);
      dropScroll(filePlace(path));
      kept.leave();
      reveal.frame(() => {
        const index = rows().findIndex((entry) => entry.file.path === path);
        if (index >= 0) list()?.scrollToIndex({ index, animated: false });
      });
    },
  };
}

export type DiffFilesState = ReturnType<typeof useDiffFiles>;

function FileHeader(props: {
  file: PaneFile; closed: boolean; countWidth: number; onToggle: () => void; onOpen?: () => void; trailing?: JSX.Element;
}) {
  const expandable = () => hasBody(props.file);
  const name = () => baseName(props.file.path);
  const folder = () => props.file.path.slice(0, -(name().length + 1));
  const toggle = () => { if (expandable()) props.onToggle(); };
  return (
    <View class="bg-background" testID={`diff-file-${props.file.path}`}>
      <View class={`group ${row} ${rowHover}`} focusable={false} onPress={toggle}>
        <IconButton icon="chevron-right" turned={!props.closed} size="small"
          label={props.closed ? t("diff.expandFile") : t("diff.collapseFile")} tip={false} disabled={!expandable()}
          onPress={toggle} testID={`diff-file-toggle-${props.file.path}`} />
        <View class="min-w-0 flex-1 flex-row items-center gap-1.5" tooltip={<Tip label={props.file.path} maxWidth={440} />}>
          <Txt weight="medium" lines={1} shrink strike={props.file.status === "deleted"}>{name()}</Txt>
          <Txt size="small" tone="4" lines={1} ellipsisStart grow>{folder()}</Txt>
        </View>
        <View class="shrink-0" classList={{
          "opacity-0 group-hover:opacity-100 group-focus-within:opacity-100": !isNarrow(),
        }}>
          <ControlRow height={24}><If when={props.onOpen}>
            <IconButton icon="file" label={t("files.open")}
              testID={`diff-file-open-${props.file.path}`} onPress={() => props.onOpen?.()} />
          </If>
          <CopyIconButton label={t("files.copyPath")}
            testID={`diff-file-copy-${props.file.path}`} text={() => props.file.path} /></ControlRow>
        </View>
        <View class="w-4 shrink-0 items-center">
          <Txt size="small" weight="semibold" tone={props.file.status === "modified" ? "4" : fileMarks[props.file.status].tone}>{fileMarks[props.file.status].letter}</Txt>
        </View>
        <DiffCounts added={props.file.added} removed={props.file.deleted} columnWidth={props.countWidth} />
        {props.trailing}
      </View>
    </View>
  );
}

export function DiffSkeleton(props: { count: number }) {
  return (
    <View testID="diff-loading" accessibilityLabel={t("diff.loading")}>
      <Each of={Array.from({ length: Math.max(1, Math.min(5, props.count)) }, (_, index) => index)}>
        {(index) => (
          <>
            <View class={row}>
              <View class="w-6 items-center"><SkeletonBar class="size-2" /></View>
              <SkeletonBar class="h-2 w-24" />
              <SkeletonBar class="h-2 w-20" />
              <View class="flex-1" />
              <SkeletonBar class="h-2 w-4" />
              <SkeletonBar class="h-2 w-8" />
              <SkeletonBar class="h-2 w-8" />
            </View>
            <If when={index() === 0}>
              <Each of={["w-28", "w-44", "w-32", "w-52", "w-40", "w-24", "w-36"]}>
                {(width) => <View class="h-5 flex-row items-center gap-3 pl-9"><SkeletonBar class="h-2 w-4" /><SkeletonBar class={`h-2 ${width()}`} /></View>}
              </Each>
            </If>
          </>
        )}
      </Each>
    </View>
  );
}

type CodeLook = { split: boolean; wrap: boolean; ignoreWhitespace?: boolean; colorScheme: DiffColorScheme };
type CodeMarks = {
  selection: FileSelection | null;
  onSelection?: (value: FileSelection) => void;
  notes?: (path: string) => DiffNote[];
  addLabel?: string;
};

function DiffCode(props: CodeLook & CodeMarks & { file: PaneFile; viewportHeight: number; place: string }) {
  const measured = signal(0);
  const height = () => measured() || estimatedHeight(props.file.patch);
  const ref = signal<DiffViewRef | null>(null);
  const scrolled = keptView(() => props.place, ref);
  const relocate = pending();
  const lines = computed(() => diffLines([props.file.patch]));
  const gaps = computed(() => hunkGaps(props.file.patch));
  const singleSide = () => props.file.status === "added" || props.file.status === "deleted";
  watch(() => [ref(), lines()] as const, ([view, index]) => {
    if (!view) return;
    relocate.frame(() => {
      const selection = props.selection;
      if (selection?.path !== props.file.path) return;
      const { side } = selection;
      const start = index.index(0, side, selection.start);
      const end = index.index(0, side, selection.end);
      void view.setSelectedLines(start === undefined || end === undefined ? null : { side, start, end });
    });
  });
  watch(computed(() => props.selection?.path), (path) => {
    if (path !== props.file.path) ref()?.setSelectedLines(null);
  });
  let held = false;
  let dragged: DiffLineRange | undefined;
  const select = (range: DiffLineRange) => {
    if (held) {
      dragged = range;
      return;
    }
    const position = lines().range(range);
    if (position) props.onSelection?.({
      path: props.file.path, side: range.side, start: position.startLine ?? position.line, end: position.line,
    });
  };
  const release = () => {
    held = false;
    const range = dragged;
    dragged = undefined;
    if (range) select(range);
  };
  const notes = computed(() => (props.notes?.(props.file.path) ?? []).flatMap((note) => {
    const line = lines().index(0, note.side, note.line);
    return line === undefined ? [] : [{ annotation: { id: note.id, side: note.side, line } satisfies DiffAnnotation, content: note.content }];
  }));
  const annotations = computed(() => notes().map(({ annotation }) => annotation));
  return (
    <View class="relative shrink-0 overflow-hidden" style={{ height: Math.min(height(), props.viewportHeight) }}
      onTouchStartCapture={() => { held = true; }} onTouchEndCapture={release} onTouchCancelCapture={release}>
      <View class="absolute inset-y-0" classList={{
        "left-0 right-0": !singleSide(),
        "right-0 w-[200%]": props.file.status === "added",
        "left-0 w-[200%]": props.file.status === "deleted",
      }}>
        <PatchView workbench patch={props.file.patch} softWrap={props.wrap} colorScheme={props.colorScheme} ignoreWhitespace={props.ignoreWhitespace}
          layout={props.split || singleSide() ? "split" : "unified"}
          viewRef={ref.set}
          onScroll={(event) => { measured.set(Math.max(lineHeight, event.contentSize.height)); scrolled(event); }}
          onSelectionChange={(range) => { if (range) select(range); }}
          annotations={annotations()}
          renderAnnotation={(annotation) => <View class="font-[family-name:system-ui]">{notes().find((note) => note.annotation.id === annotation.id)?.content()}</View>}
          renderAddAnnotation={props.addLabel ? (range) => <View class={`bg-ink ${corner.glyph}`}>
            <MicroButton icon="plus" tone="on-ink" tip={false} label={props.addLabel ?? ""} testID="diff-add-comment"
              onPress={() => { ref()?.setSelectedLines(range); select(range); }} />
          </View> : undefined}
          renderSeparator={(separator) => <View class="h-5 min-w-0 flex-row items-center gap-2 bg-background pl-14 pr-3">
            <If when={gaps()[separator.gap] || separator.header}>
              <Txt size="small" tone="4">{t("diff.hunkSeparator")}</Txt>
            </If>
            <If when={gaps()[separator.gap]}>
              {(count) => <Txt size="small" tone="4">{tn("diff.unchangedLines", count())}</Txt>}
            </If>
            <If when={separator.header}>
              {(context) => <Txt size="small" tone="4" lines={1} shrink>{context()}</Txt>}
            </If>
          </View>}
        />
      </View>
    </View>
  );
}

export function DiffFileList(props: CodeLook & CodeMarks & {
  state: DiffFilesState;
  testID: string;
  tree: DiffTree;
  onOpen?: (path: string) => void;
  large?: (file: PaneFile) => JSX.Element;
  trailing?: (file: PaneFile) => JSX.Element;
  bottomInset?: number;
}) {
  const state = props.state;
  const overCode = () => props.tree.shown && props.tree.overlay;
  const pickTree = (path: string) => {
    if (overCode()) props.tree.toggle();
    state.reveal(path);
  };
  return (
    <View class="relative min-h-0 min-w-0 flex-1 flex-row">
      <If when={props.tree.mounted}>
        <View class="border-r border-line-1" style={{ width: props.tree.overlay ? treeOverlay : treeRail }}
          testID={props.tree.overlay ? "diff-tree-overlay" : "diff-tree-rail"} classList={{
            hidden: !props.tree.shown, "shrink-0": !props.tree.overlay,
            "absolute inset-y-0 left-0 z-20 bg-raised shadow-lg": props.tree.overlay,
          }}>
          <If when={props.tree.overlay}>
            <View class="h-9 flex-row items-center justify-between pl-4 pr-2.5">
              <Txt size="small" tone="3">{tn("diff.files", state.files().length)}</Txt>
              <IconButton icon="close" size="small" label={t("common.close")} onPress={props.tree.toggle} />
            </View>
          </If>
          <DiffFileTree files={state.files()} onPick={pickTree} accessory={props.trailing} place={`tree:${state.place()}`} />
        </View>
      </If>
      <List ref={state.list.set} testID={props.testID} each={state.rows()} keyExtractor={rowKey} onScroll={state.scrolled}
        class="min-h-0 min-w-0 flex-1" stickyHeaderIndices={state.sticky()} estimatedItemSize={headerHeight} scrollbar={scrollbarTheme} smoothWheel
        contentStyle={{ paddingBottom: props.bottomInset ?? 0 }}
        onLayout={({ bounds }) => state.viewportHeight.set(Math.max(20, bounds.size.height - headerHeight))}>
        {(entry) => <If when={entry().kind === "header"} else={
          <If when={entry().file.patch} else={props.large?.(entry().file)}>
            <Each of={[entry().file]} key={(file) => file.path}>
              {(file) => <DiffCode file={file()} place={state.filePlace(file().path)} split={props.split} wrap={props.wrap} ignoreWhitespace={props.ignoreWhitespace} colorScheme={props.colorScheme}
                viewportHeight={state.viewportHeight()} selection={props.selection} onSelection={props.onSelection} notes={props.notes} addLabel={props.addLabel} />}
            </Each>
          </If>
        }>
          <FileHeader file={entry().file} closed={state.closed(entry().file.path)} countWidth={state.countWidth()}
            onToggle={() => state.toggle(entry().file.path)} onOpen={props.onOpen && (() => props.onOpen?.(entry().file.path))}
            trailing={props.trailing?.(entry().file)} />
        </If>}
      </List>
      <If when={overCode()}>
        <View class="absolute inset-0 z-10">
          <Pressable shape="fill" label={t("diff.hideTree")} onPress={props.tree.toggle}>
            <View class="flex-1 bg-ink/10" />
          </Pressable>
        </View>
      </If>
    </View>
  );
}
