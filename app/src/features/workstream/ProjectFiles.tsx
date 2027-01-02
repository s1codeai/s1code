import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { joinDots, storageSize, tn } from "../../i18n/format";
import { desktopText } from "../../i18n/locale";
import { task } from "../../lib/reactive";
import { rejectionText } from "../../shared/drafts";
import { failureText } from "../../shared/failures";
import { report, reportAsync, reveal } from "../../shared/feedback";
import { chooseFilter, projectFilter, type ShelfFilter } from "../../shared/projectPanel";
import { isOnline, LOCAL } from "../../store/session";
import { composerDrafts, type Chosen } from "../../store/threads";
import type { MemoryEntryView, ThreadView, WorkstreamFileView, WorkstreamUploadView } from "../../store/types";
import { addFiles, dismissFileUpload, makeFolder, workstreamBook } from "../../store/workstreams";
import { FileIcon } from "../../ui/FileIcon";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { IconButton, MicroButton } from "../../ui/IconButton";
import { InlineInput } from "../../ui/InlineInput";
import { isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { ContextMenu, Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { FailureMark, failureSlot, pressedSlot } from "../../ui/failure";
import { Spinner } from "../../ui/motion";
import { PageTabs } from "../../ui/PageTabs";
import { Pressable } from "../../ui/Pressable";
import { errorStatus, StatusLine } from "../../ui/Status";
import { itemFrame } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { VirtualRows } from "../../ui/VirtualRows";
import { baseName } from "../thread/paths";
import { plainMarkdown } from "../thread/preview";
import { crumbs, freeName, inPairs, parentOf, shelfOf, shelvesOf, type Shelf, type ShelfPart } from "./files";
import { latestLine } from "./memory";
import { Empty, PaneBar, PaneScroll, Search, Waiting } from "./parts";
import { ItemCard } from "./ItemCard";
import { FileMenuItems, FileMore, NameEditor, stamp } from "./FileActions";
import { showProjectFile, showProjectPage } from "./viewer";

const SLASH = "/";
type Shelved = { project: ThreadView; file: WorkstreamFileView; onOpen: () => void };

function FileRow(props: Shelved & { found: boolean; count: number }) {
  const failure = failureSlot();
  const renaming = signal(false);
  const acted = () => ({ project: props.project, file: props.file, onRename: (on: boolean) => renaming.set(on) });
  const author = () => props.file.byUser ? t("files.project.byYou") : props.file.threadTitle ?? "";
  const detail = () => {
    const place = props.found && parentOf(props.file.path);
    const size = props.file.folder ? tn("files.project.items", props.count) : storageSize(props.file.sizeBytes);
    return joinDots([place || "", author(), size, isNarrow() ? stamp(props.file.modifiedAt) : ""].filter(Boolean));
  };
  return (
    <ContextMenu failure={failure} trigger={
      <ListItem testID={`project-file-${props.file.path}`} label={baseName(props.file.path)} tone="1"
        editor={renaming() ? <NameEditor {...acted()} /> : undefined}
        leading={props.file.folder ? <Icon name="folder" size={16} tone="3" /> : <FileIcon path={props.file.path} size={16} />}
        description={<Txt size="small" tone="3" lines={1}>{detail()}</Txt>}
        accessory={<FailureMark slot={failure} />}
        trailing={props.file.pinned ? <Icon name="pin" size={14} tone="3" /> : undefined}
        trailingLabel={<Txt size="small" tone="4" lines={1} tabular>{stamp(props.file.modifiedAt)}</Txt>}
        actionsOverlay
        actions={<FileMore {...acted()} failure={failure} />}
        onPress={props.onOpen} />
    }>
      <FileMenuItems {...acted()} />
    </ContextMenu>
  );
}

function UploadRow(props: { upload: WorkstreamUploadView }) {
  const failure = () => props.upload.failure;
  return (
    <View class="h-9 flex-row items-center gap-2 px-2" testID={`project-upload-${props.upload.name}`}>
      <If when={failure()} else={<Spinner size={14} />}><Icon name="alert-circle" size={16} tone="destructive" /></If>
      <Txt lines={1} shrink>{props.upload.name}</Txt>
      <If when={failure()}>
        {(code) => (
          <>
            <View class="min-w-0 flex-1"><StatusLine status={errorStatus(failureText(code(), props.upload.failureDetail))} /></View>
            <MicroButton icon="close" label={t("common.close")} onPress={() => dismissFileUpload(props.upload.id)} />
          </>
        )}
      </If>
    </View>
  );
}

const filterLabels: Record<ShelfFilter, () => string> = {
  all: () => t("files.project.all"),
  known: () => t("files.project.known"),
  made: () => t("files.project.made"),
  reference: () => t("files.project.reference"),
};
const filters: ShelfFilter[] = ["all", "known", "made", "reference"];

const partLabels: Record<ShelfPart, () => string> = {
  pinned: () => t("files.project.pinned"),
  made: () => t("files.project.made"),
  reference: () => t("files.project.reference"),
};

const emptyHints: Record<ShelfFilter, () => string> = {
  all: () => t("files.project.emptyHint"),
  known: () => "",
  made: () => t("files.project.madeEmpty"),
  reference: () => t("files.project.referenceEmpty"),
};

function KnownCard(props: { icon: IconName; title: string; note?: string; text: string; testID: string; onPress: () => void }) {
  return (
    <View class="min-w-0 w-1/2 px-1.5">
      <Pressable shape="item" label={props.title} testID={props.testID} onPress={props.onPress}>
        <View class={`h-25 w-full gap-1 overflow-hidden px-3 py-2.5 ${itemFrame}`}>
          <View class="flex-row items-center gap-1.5">
            <Icon name={props.icon} tone="2" />
            <Txt weight="medium" lines={1} grow>{props.title}</Txt>
            <If when={props.note}>{(note) => <Txt size="small" tone="4" lines={1} tabular>{note()}</Txt>}</If>
          </View>
          <Txt size="small" tone="3" lines={3}>{props.text}</Txt>
        </View>
      </Pressable>
    </View>
  );
}

function Known(props: { project: ThreadView; brief: string; entries: MemoryEntryView[] }) {
  return (
    <View class="w-full flex-row pb-2" testID="project-known">
      <KnownCard icon="details" title={t("workstream.page.brief")} text={plainMarkdown(props.brief) || t("workstream.briefPlaceholder")} testID="project-known-brief"
        onPress={() => showProjectPage(props.project, { kind: "brief" })} />
      <KnownCard icon="history" title={t("workstream.page.memory")} note={props.entries.length ? String(props.entries.length) : undefined} text={latestLine(props.entries) ?? t("memory.empty")} testID="project-known-memory"
        onPress={() => showProjectPage(props.project, { kind: "memory" })} />
    </View>
  );
}

function Label(props: { text: string }) {
  return <View class="h-8 justify-end px-2 pb-1.5"><Txt size="small" tone="3">{props.text}</Txt></View>;
}

function ShelfCard(props: Shelved) {
  return (
    <View class="min-w-0 w-1/2 px-1.5 pb-3">
      <ItemCard project={props.project} path={props.file.path} file={props.file.file} entry={props.file} size="shelf" testID={`project-page-open-${props.file.path}`} onOpen={props.onOpen} />
    </View>
  );
}

const CARD_ROW = 154;
const FILE_ROW = 44;

type Shelving = { files: WorkstreamFileView[]; shelved: (file: WorkstreamFileView) => Shelved };

function ShelfItems(props: Shelving & { shelf: Shelf; found: boolean }) {
  const count = (path: string) => props.files.filter((file) => parentOf(file.path) === path).length;
  return (
    <>
      <If when={props.shelf.pages.length > 0}>
        <View class="w-full pt-0.5">
          <VirtualRows each={inPairs(props.shelf.pages)} keyExtractor="index" estimatedItemSize={CARD_ROW}>
            {(pair) => <View class="w-full flex-row"><Each of={pair()} key={(file) => file.path}>{(file) => <ShelfCard {...props.shelved(file())} />}</Each></View>}
          </VirtualRows>
        </View>
      </If>
      <VirtualRows each={props.shelf.rows} keyExtractor={(file) => file.path} estimatedItemSize={FILE_ROW}>
        {(file) => <FileRow {...props.shelved(file())} found={props.found} count={count(file().path)} />}
      </VirtualRows>
    </>
  );
}

function Crumbs(props: { folder: string; onOpen: (folder: string) => void }) {
  return (
    <View class="min-w-0 flex-row items-center px-1 pb-1" testID="project-files-crumbs">
      <Pressable shape="branch" label={t("workstream.tab.files")} testID="project-files-root" onPress={() => props.onOpen("")}><Txt tone="3">{t("workstream.tab.files")}</Txt></Pressable>
      <Each of={crumbs(props.folder)} key={(crumb) => crumb.path}>
        {(crumb) => (
          <>
            <Txt tone="4">{SLASH}</Txt>
            <Pressable shape="branch" label={crumb().name} testID={`project-files-crumb-${crumb().path}`} onPress={() => props.onOpen(crumb().path)}><Txt lines={1} tone={crumb().path === props.folder ? "1" : "3"}>{crumb().name}</Txt></Pressable>
          </>
        )}
      </Each>
    </View>
  );
}

function createShelf(project: () => ThreadView) {
  const book = workstreamBook(project);
  const folder = signal("");
  const query = signal<string | null>(null);
  const added = signal<string | null>(null);
  const refused = signal<string | null>(null);
  const here = () => (folder() && book().files.some((file) => file.folder && file.path === folder()) ? folder() : "");
  const needle = () => (query() ?? "").trim();
  const take = async (chosen: Chosen | null) => {
    if (!chosen) return report({ ok: false }, failureText, pressedSlot());
    refused.set(null);
    const rejected = await addFiles(project(), here() || undefined, chosen);
    if (rejected.length) refused.set(rejected.map(rejectionText).join("\n"));
  };
  const enter = (path: string) => {
    query.set(null);
    folder.set(path);
  };
  const taken = () => new Set(book().files.filter((file) => parentOf(file.path) === here()).map((file) => baseName(file.path)));
  return {
    book, here, needle, take, enter,
    query: () => query(),
    search: (text: string | null) => query.set(text),
    added: () => added(),
    refused: () => refused(),
    pick: task(async () => take(await composerDrafts.pickFiles().catch(() => null))),
    addFolder: () => added.set(freeName(taken(), t("files.project.newFolder"))),
    nameFolder: (value: string | null) => {
      const name = value?.trim();
      added.set(null);
      if (name) void reportAsync(makeFolder(project(), here() ? `${here()}/${name}` : name));
    },
    shelved: (file: WorkstreamFileView): Shelved => ({
      project: project(), file,
      onOpen: () => (file.folder ? enter(file.path) : showProjectFile(project(), file.file, file.threadId)),
    }),
  };
}

type ShelfState = ReturnType<typeof createShelf>;

function ShelfBar(props: { project: ThreadView; state: ShelfState }) {
  const { state } = props;
  const online = () => isOnline(props.project.envId);
  const tools = () => (
    <>
      <IconButton icon="search" label={t("files.project.search")} tip testID="project-files-find" onPress={() => state.search("")} />
      <Menu label={t("files.project.add")} align="end" trigger={<MenuIconTrigger icon="plus" label={t("files.project.add")} testID="project-files-add" />}>
        <MenuItem icon="file" label={t("files.project.addFiles")} disabled={!online()} testID="project-files-pick" onSelect={() => void state.pick()} />
        <MenuItem icon="folder" label={t("files.project.newFolder")} disabled={!online()} testID="project-files-folder" onSelect={state.addFolder} />
        <If when={props.project.envId === LOCAL && state.book().root}>
          <MenuSeparator />
          <MenuItem icon="folder-open" label={desktopText("files.revealInFinder")} testID="project-files-reveal" onSelect={() => reveal(state.book().root)} />
        </If>
      </Menu>
    </>
  );
  return (
    <If when={state.query() === null} else={
      <PaneBar>
        <View class="min-w-0 flex-1 px-1.5"><Search value={state.query() ?? ""} placeholder={t("files.project.search")} testID="project-files-search" onChange={state.search} onClose={() => state.search(null)} /></View>
      </PaneBar>
    }>
      <PaneBar actions={tools()}>
        <PageTabs variant="filter" label={t("workstream.tab.files")} value={projectFilter(props.project, "files")} options={filters.map((value) => ({ value, label: filterLabels[value](), testID: `project-files-${value}` }))}
          onChange={(next) => {
            state.enter("");
            chooseFilter(props.project, "files", next);
          }} />
      </PaneBar>
    </If>
  );
}

function ShelfView(props: { project: ThreadView; state: ShelfState; filter: ShelfFilter }) {
  const { state } = props;
  const files = () => state.book().files;
  const inside = () => state.here() !== "" || state.needle() !== "";
  const found = computed(() => shelfOf(files(), state.here(), state.needle()));
  const shelves = computed(() => shelvesOf(files(), props.filter));
  const knows = () => !inside() && (props.filter === "all" || props.filter === "known");
  const bare = () => !inside() && props.filter !== "known" && shelves().length === 0 && state.book().uploads.length === 0 && !state.added();
  return (
    <>
      <If when={state.here()}>{(folder) => <Crumbs folder={folder()} onOpen={state.enter} />}</If>
      <Each of={state.book().uploads} key={(upload) => upload.id}>{(upload) => <UploadRow upload={upload()} />}</Each>
      <If when={state.added()}>
        {(name) => (
          <ListItem testID="project-folder-new" label={name()} tone="1" leading={<Icon name="folder" size={16} tone="3" />}
            editor={<InlineInput testID="project-folder-name" value={name()} label={t("files.project.newFolder")} onDone={state.nameFolder} />} />
        )}
      </If>
      <If when={knows()}><Known project={props.project} brief={state.book().brief} entries={state.book().entries} /></If>
      <If when={inside()} else={
        <Each of={shelves()} key={({ part }) => part}>
          {(entry) => (
            <View class="pb-1" testID={`project-shelf-${entry().part}`}>
              <If when={props.filter === "all"}><Label text={partLabels[entry().part]()} /></If>
              <ShelfItems files={files()} shelved={state.shelved} shelf={entry().shelf} found={false} />
            </View>
          )}
        </Each>
      }>
        <ShelfItems files={files()} shelved={state.shelved} shelf={found()} found={state.needle() !== ""} />
        <If when={found().rows.length + found().pages.length === 0}><View class="px-2 py-3"><Txt tone="3">{state.needle() ? t("files.project.noMatch") : t("files.project.emptyFolder")}</Txt></View></If>
      </If>
      <If when={bare()}><Empty title={t("files.project.empty")} text={emptyHints[props.filter]()} testID="project-files-empty" /></If>
    </>
  );
}

export function ProjectFiles(props: { project: ThreadView }) {
  const state = createShelf(() => props.project);
  const filter = () => projectFilter(props.project, "files");
  const head = () => (
    <>
      <ShelfBar project={props.project} state={state} />
      <If when={state.refused()}>{(text) => <View class="px-4 py-2"><StatusLine status={errorStatus(text())} multiline /></View>}</If>
    </>
  );
  return (
    <View class="min-h-0 flex-1" testID="project-files" onFileDrop={(event) => { if (isOnline(props.project.envId)) void state.take(event); }}>
      <PaneScroll project={props.project} class="px-2.5 pb-6 pt-3" head={head()}>
        <Waiting loaded={state.book().contentsLoaded} error={state.book().error}>
          <View class="flex-1"><ShelfView project={props.project} state={state} filter={filter()} /></View>
        </Waiting>
      </PaneScroll>
    </View>
  );
}
