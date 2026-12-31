import { cleanup, computed, List, signal, View, type JSX, type ListRef, type Point } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { watch } from "../../lib/reactive";
import { dropScroll, keptList, keptView } from "../../lib/scroll";
import { pending } from "../../lib/timers";
import { CopyIconButton } from "../../shared/CopyButton";
import { DiffCounts } from "../../shared/DiffCounts";
import { diffPrefs } from "../../shared/diffPrefs";
import { control, corner } from "../../ui/control";
import { FileIcon } from "../../ui/FileIcon";
import { foldAtRest, FoldMark, foldOnHover, foldRow } from "../../ui/FoldMark";
import { IconButton, MicroButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { ContextMenu, OwnItems } from "../../ui/Menu";
import { numberColumn, patchLine, PatchRuler, PatchView, wrapColumns, type DiffAnnotation, type DiffFile, type DiffLineRange, type DiffViewRef } from "../../ui/PatchView";
import { Pressable } from "../../ui/Pressable";
import { AroundMenu } from "../../ui/RowHold";
import { scrollbarTheme } from "../../ui/scrollbar";
import { Skeleton, SkeletonBar } from "../../ui/Skeleton";
import { rowHeld, rowHover } from "../../ui/styles";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import type { DiffColorScheme } from "../../store/types";
import { diffLines } from "../forge/diffLines";
import { baseName } from "../thread/paths";
import { fileMarks, DiffFileTree } from "./DiffFileTree";
import type { DiffTree } from "./DiffOptions";
import { diffSelection, type SelectionRecord } from "./selection";
import { pacedMounts } from "./pacedMounts";
import { diffChunkPath, hunkGaps, lastPatchLine, patchChunks, patchLineTotals, patchRows } from "./patch";

export type PaneFile = Pick<DiffFile, "path" | "status" | "added" | "deleted"> & { patch: string; tooLarge?: boolean };
export type FileSelection = { path: string; side: DiffLineRange["side"]; start: number; end: number };
export type DiffNote = { id: string; side: DiffLineRange["side"]; line: number; content: () => JSX.Element };

const row = `${control[28].height} w-full min-w-0 flex-row items-center gap-2 pl-4 pr-3.5`;
const treeRail = 180;
const treeOverlay = 220;
const headerHeight = 28;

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

const heights = new WeakMap<PaneFile, { look: string; height: number }>();
const isOneSided = (file: PaneFile) => file.status === "added" || file.status === "deleted";
const hiddenGutter = (file: PaneFile) => file.status === "added" ? numberColumn(lastPatchLine(file.patch)) : 0;

const lookKey = ({ split, wrap, state }: CodeProps) => [patchLine(), split, wrap ? state.width() : 0].join();

function bodyHeight(look: CodeProps, measured = 0) {
  const room = look.state.viewportHeight();
  if (measured) return Math.min(measured, room);
  const file = look.file;
  const key = lookKey(look);
  const known = heights.get(file);
  if (known?.look === key) return Math.min(known.height, room);
  if (Math.max(file.added, file.deleted) * patchLine() >= room) return room;
  const split = look.split && !isOneSided(file);
  const width = look.wrap ? look.state.width() : 0;
  const columns = width > 0 ? wrapColumns(width + hiddenGutter(file), lastPatchLine(file.patch), split ? "split" : "both") : Infinity;
  const height = Math.max(1, patchRows(file.patch, split, columns)) * patchLine();
  heights.set(file, { look: key, height });
  return Math.min(height, room);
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

const largeLines = 1000;
const largeBytes = 200 * 1024;

export function startsClosed(file: PaneFile, index: number, count: number) {
  if (file.tooLarge || file.added + file.deleted > largeLines || file.patch.length > largeBytes) return true;
  return diffPrefs().filesCollapsed && count > 3 && index > 0;
}

export function useDiffFiles(files: () => PaneFile[], fold: {
  place: () => string | null;
  closed: (file: PaneFile, index: number) => boolean;
  set: (path: string, closed: boolean) => void;
}) {
  const list = signal<ListRef | null>(null);
  const viewportHeight = signal(640);
  const width = signal(0);
  const reveal = pending();
  const pendingLine = signal<{ place: string; side: DiffLineRange["side"]; line: number } | null>(null);
  const closed = computed(() => new Set(files().flatMap((file, index) => !hasBody(file) || fold.closed(file, index) ? [file.path] : [])));
  const rows = computed(() => files().flatMap((file) => {
    const { header, body } = rowsOf(file);
    return closed().has(file.path) ? [header] : [header, body];
  }));
  const mounts = pacedMounts();
  const kept = keptList(list, fold.place, () => rows().map(rowKey));
  const filePlace = (path: string) => JSON.stringify([fold.place(), path]);
  const sticky = computed(() => rows().flatMap((entry, index) => entry.kind === "header" ? [index] : []));
  const countWidth = computed(() => files().reduce((width, file) =>
    Math.max(width, 8 * (1 + String(Math.max(file.added, file.deleted)).length)), 32));
  return {
    files, rows, sticky, countWidth, list, viewportHeight, width, mounts, pendingLine,
    scrolled: ({ offset }: { offset: Point }) => { mounts.scrolled(offset.y); kept.scrolled(); },
    filePlace, place: fold.place,
    closed: (path: string) => closed().has(path),
    allClosed: () => files().length > 0 && closed().size === files().length,
    toggle: (path: string) => fold.set(path, !closed().has(path)),
    reveal(path: string, range?: Pick<FileSelection, "side" | "start">) {
      fold.set(path, false);
      const place = filePlace(path);
      dropScroll(place);
      kept.leave();
      pendingLine.set(range ? { place, side: range.side, line: range.start - 1 } : null);
      reveal.frame(() => {
        if (filePlace(path) !== place) return;
        const index = rows().findIndex((entry) => entry.file.path === path);
        if (index >= 0) list()?.scrollToIndex({ index, animated: false });
      });
    },
  };
}

export type DiffFilesState = ReturnType<typeof useDiffFiles>;

function FileMark(props: { file: PaneFile; closed: boolean; onToggle: () => void }) {
  return (
    <If when={hasBody(props.file)} else={<FileIcon path={props.file.path} />}>
      <Pressable shape="rowMark" label={props.closed ? t("diff.expandFile") : t("diff.collapseFile")} expanded={!props.closed}
        onPress={props.onToggle} testID={`diff-file-toggle-${props.file.path}`}>
        <FoldMark open={!props.closed}><FileIcon path={props.file.path} /></FoldMark>
      </Pressable>
    </If>
  );
}

function FileName(props: { file: PaneFile; onOpen?: () => void }) {
  const name = () => baseName(props.file.path);
  const folder = () => props.file.path.slice(0, -(name().length + 1));
  const opens = () => props.file.status === "deleted" ? undefined : props.onOpen;
  const tip = () => <Tip label={props.file.path} maxWidth={440} />;
  const words = () => (
    <View class="min-w-0 shrink flex-row items-center gap-1.5">
      <Txt weight="medium" lines={1} shrink linked={opens() !== undefined} strike={props.file.status === "deleted"}>{name()}</Txt>
      <If when={folder()}>
        <View class="min-w-0 shrink-[1000]"><Txt size="small" tone="4" lines={1} ellipsisStart linked={opens() !== undefined}>{folder()}</Txt></View>
      </If>
    </View>
  );
  return (
    <If when={opens()} else={<View class="min-w-0 shrink" tooltip={tip()}>{words()}</View>}>
      {(open) => <Pressable shape="link" opensUrl label={props.file.path} description={t("files.open")} tooltip={tip()}
        testID={`diff-file-open-${props.file.path}`} onPress={() => open()()}>{words()}</Pressable>}
    </If>
  );
}

function FileHeader(props: {
  file: PaneFile; closed: boolean; countWidth: number; onToggle: () => void; onOpen?: () => void; trailing?: JSX.Element;
}) {
  const around = AroundMenu();
  const toggle = () => { if (hasBody(props.file)) props.onToggle(); };
  const copy = () => <CopyIconButton size="small" label={t("files.copyPath")} testID={`diff-file-copy-${props.file.path}`} text={() => props.file.path} />;
  return (
    <View class="bg-background" testID={`diff-file-${props.file.path}`}>
      <View class={`${foldRow} ${row} ${rowHover}`} classList={{ [rowHeld]: around?.() === true }} focusable={false} onPress={toggle}>
        <FileMark file={props.file} closed={props.closed} onToggle={toggle} />
        <View class="min-w-0 flex-1 flex-row"><FileName file={props.file} onOpen={props.onOpen} /></View>
        <If when={isNarrow()}>{copy()}</If>
        <View class={`relative shrink-0 items-center justify-center ${control[24].square}`}>
          <View class={isNarrow() ? "" : foldAtRest}>
            <Txt size="small" weight="semibold" tone={props.file.status === "modified" ? "4" : fileMarks[props.file.status].tone}>{fileMarks[props.file.status].letter}</Txt>
          </View>
          <If when={!isNarrow()}><View class={foldOnHover}>{copy()}</View></If>
        </View>
        <DiffCounts added={props.file.added} removed={props.file.deleted} columnWidth={props.countWidth} />
        {props.trailing}
      </View>
    </View>
  );
}

export function DiffSkeleton(props: { count: number }) {
  return (
    <Skeleton testID="diff-loading" label={t("diff.loading")}>
      <Each of={Array.from({ length: Math.max(1, Math.min(5, props.count)) }, (_, index) => index)}>
        {(index) => (
          <>
            <View class={row}>
              <View class="w-4 items-center"><SkeletonBar class="size-2" /></View>
              <SkeletonBar class="h-2 w-24" />
              <SkeletonBar class="h-2 w-20" />
              <View class="flex-1" />
              <SkeletonBar class="h-2 w-4" />
              <SkeletonBar class="h-2 w-8" />
              <SkeletonBar class="h-2 w-8" />
            </View>
            <If when={index() === 0}>
              <Each of={["w-28", "w-44", "w-32", "w-52", "w-40", "w-24", "w-36"]}>
                {(width) => <View class="h-5 flex-row items-center gap-3 pl-10"><SkeletonBar class="h-2 w-4" /><SkeletonBar class={`h-2 ${width()}`} /></View>}
              </Each>
            </If>
          </>
        )}
      </Each>
    </Skeleton>
  );
}

type CodeLook = { split: boolean; wrap: boolean; ignoreWhitespace?: boolean; colorScheme: DiffColorScheme };
type CodeMarks = {
  selection: FileSelection | null;
  onSelection: (value: FileSelection) => void;
  notes?: (path: string) => DiffNote[];
  addLabel?: string;
};

type DiffMenus = { fileItems: (file: PaneFile) => JSX.Element; lineItems: (record: SelectionRecord) => JSX.Element };
type CodeProps = CodeLook & CodeMarks & DiffMenus & { file: PaneFile; state: DiffFilesState };

function PointedLine(props: { range: DiffLineRange; ranges: Set<DiffLineRange>; children: JSX.Element }) {
  const { range, ranges } = props;
  ranges.add(range);
  cleanup(() => ranges.delete(range));
  return <>{props.children}</>;
}

function DiffBody(props: CodeProps) {
  const ready = props.state.mounts.claim();
  return (
    <If when={ready()} else={<View style={{ height: bodyHeight(props) }} />}>
      <DiffCode {...props} />
    </If>
  );
}

function DiffCode(props: CodeProps) {
  const measured = signal(0);
  const ref = signal<DiffViewRef | null>(null);
  const place = () => props.state.filePlace(props.file.path);
  const scrolled = keptView(place, ref);
  watch(() => [ref(), props.state.pendingLine()] as const, ([view, target]) => {
    if (!view || !target || target.place !== place()) return;
    view.revealLine(target.side, target.line, { path: props.file.path, vertical: "center", animated: false });
    props.state.pendingLine.set(null);
  });
  const relocate = pending();
  const lines = computed(() => diffLines([props.file.patch]));
  const gaps = computed(() => hunkGaps(props.file.patch));
  watch(() => [ref(), props.file.patch] as const, ([view]) => {
    if (!view || props.selection?.path !== props.file.path) return;
    relocate.frame(() => {
      const selection = props.selection;
      if (selection?.path !== props.file.path) return;
      const index = lines();
      const { side } = selection;
      const start = index.index(0, side, selection.start);
      const end = index.index(0, side, selection.end);
      void view.setSelectedLines(start === undefined || end === undefined ? null : { side, start, end });
    });
  });
  watch(computed(() => props.selection?.path), (path) => {
    if (path !== props.file.path) ref()?.setSelectedLines(null);
  });
  const pointed = new Set<DiffLineRange>();
  const pointedRecord = () => {
    const range = [...pointed].at(-1);
    const position = range && lines().range(range);
    if (range && position) {
      return fileSelectionRecord(props.file, { path: props.file.path, side: range.side, start: position.startLine ?? position.line, end: position.line });
    }
    return props.selection?.path === props.file.path ? fileSelectionRecord(props.file, props.selection) : null;
  };
  let held = false;
  let dragged: DiffLineRange | undefined;
  const select = (range: DiffLineRange) => {
    if (held) {
      dragged = range;
      return;
    }
    const position = lines().range(range);
    if (position) props.onSelection({
      path: props.file.path, side: range.side, start: position.startLine ?? position.line, end: position.line,
    });
  };
  const release = () => {
    held = false;
    const range = dragged;
    dragged = undefined;
    if (range) select(range);
  };
  const notes = computed(() => {
    const items = props.notes?.(props.file.path);
    if (!items?.length) return;
    const annotations: DiffAnnotation[] = [];
    const content = new Map<string, DiffNote["content"]>();
    const index = lines();
    for (const note of items) {
      const line = index.index(0, note.side, note.line);
      if (line === undefined) continue;
      annotations.push({ id: note.id, side: note.side, line });
      content.set(note.id, note.content);
    }
    return { annotations, content };
  });
  const code = () => (
    <View class="relative shrink-0 overflow-hidden" style={{ height: bodyHeight(props, measured()) }}
      onTouchStartCapture={() => { held = true; }} onTouchEndCapture={release} onTouchCancelCapture={release}>
      <View class="absolute inset-y-0 right-0" style={{ left: -hiddenGutter(props.file) }}>
        <PatchView patch={props.file.patch} softWrap={props.wrap} colorScheme={props.colorScheme} ignoreWhitespace={props.ignoreWhitespace}
          layout={props.split && !isOneSided(props.file) ? "split" : "unified"}
          viewRef={ref.set}
          onScroll={(event) => {
            const tall = Math.max(patchLine(), event.contentSize.height);
            if (tall !== measured()) {
              heights.set(props.file, { look: lookKey(props), height: tall });
              measured.set(tall);
            }
            scrolled(event);
          }}
          onLineSelectionChange={({ range }) => { if (range) select(range); }}
          annotations={notes()?.annotations}
          renderAnnotation={props.notes ? (annotation) => <View class="font-[family-name:system-ui]">{notes()?.content.get(annotation.id)?.()}</View> : undefined}
          renderAddAnnotation={(range) => <PointedLine range={range} ranges={pointed}>
            <If when={props.addLabel}>
              {(label) => <View class={`bg-ink ${corner.glyph}`}>
                <MicroButton icon="plus" tone="on-ink" tip={false} label={label()} testID="diff-add-comment"
                  onPress={() => { ref()?.setSelectedLines(range); select(range); }} />
              </View>}
            </If>
          </PointedLine>}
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
  return (
    <ContextMenu area trigger={code()}>
      <OwnItems of={props.file} items={(file) => {
        const record = pointedRecord();
        return record ? props.lineItems(record) : props.fileItems(file);
      }} />
    </ContextMenu>
  );
}

export function DiffFileList(props: CodeLook & CodeMarks & DiffMenus & {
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
      <PatchRuler />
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
          <DiffFileTree files={state.files()} onPick={pickTree} accessory={props.trailing} items={props.fileItems} place={`tree:${state.place()}`} />
        </View>
      </If>
      <List ref={state.list.set} testID={props.testID} each={state.rows()} keyExtractor={rowKey} onScroll={state.scrolled}
        class="min-h-0 min-w-0 flex-1" stickyHeaderIndices={state.sticky()} estimatedItemSize={headerHeight} scrollbar={scrollbarTheme} smoothWheel
        contentStyle={{ paddingBottom: props.bottomInset ?? 0 }}
        onLayout={({ bounds }) => {
          state.viewportHeight.set(Math.max(20, bounds.size.height - headerHeight));
          state.width.set(bounds.size.width);
        }}>
        {(entry) => <If when={entry().kind === "header"} else={
          <If when={entry().file.patch} else={props.large?.(entry().file)}>
            <Each of={[entry().file]} key={(file) => file.path}>
              {(file) => <DiffBody state={state} file={file()} split={props.split} wrap={props.wrap} ignoreWhitespace={props.ignoreWhitespace} colorScheme={props.colorScheme}
                selection={props.selection} onSelection={props.onSelection} notes={props.notes} addLabel={props.addLabel}
                fileItems={props.fileItems} lineItems={props.lineItems} />}
            </Each>
          </If>
        }>
          <ContextMenu trigger={
            <FileHeader file={entry().file} closed={state.closed(entry().file.path)} countWidth={state.countWidth()}
              onToggle={() => state.toggle(entry().file.path)} onOpen={props.onOpen && (() => props.onOpen?.(entry().file.path))}
              trailing={props.trailing?.(entry().file)} />
          }>
            <OwnItems of={entry().file} items={props.fileItems} />
          </ContextMenu>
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
