import { computed, signal, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { formatStamp, joinDots, storageSize, tn } from "../../i18n/format";
import { desktopText } from "../../i18n/locale";
import { task } from "../../lib/reactive";
import { confirmAndRun } from "../../shared/confirm";
import { rejectionText } from "../../shared/drafts";
import { failureText } from "../../shared/failures";
import { report, reportAsync, reveal } from "../../shared/feedback";
import { chooseFilter, projectFilter, type ShelfFilter } from "../../shared/projectPanel";
import { isOnline, LOCAL } from "../../store/session";
import { composerDrafts, type Chosen } from "../../store/threads";
import type { MemoryEntryView, ThreadView, WorkstreamFileView, WorkstreamUploadView } from "../../store/types";
import { addFiles, dismissFileUpload, makeFolder, moveFile, pinFile, removeFile, workstreamBook } from "../../store/workstreams";
import { corner } from "../../ui/control";
import { ControlRow } from "../../ui/ControlRow";
import { FileIcon } from "../../ui/FileIcon";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { IconButton, MicroButton } from "../../ui/IconButton";
import { InlineInput } from "../../ui/InlineInput";
import { isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { ContextMenu, Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { FailureMark, failureSlot, pressedSlot, type FailureSlot } from "../../ui/failure";
import { Spinner } from "../../ui/motion";
import { PageTabs } from "../../ui/PageTabs";
import { Pressable } from "../../ui/Pressable";
import { rowHold, RowHold } from "../../ui/RowHold";
import { errorStatus, StatusLine } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { prefs } from "../settings/prefs";
import { sidebarNow } from "../sidebar/view";
import { downloadFile } from "../thread/openFile";
import { baseName } from "../thread/paths";
import { plainMarkdown } from "../thread/preview";
import { crumbs, freeName, parentOf, shelfOf, shelvesOf, type Shelf, type ShelfPart } from "./files";
import { fileItem } from "./items";
import { latestLine } from "./memory";
import { NearContext, nearScroll } from "../../lib/near";
import { Empty, Filtered, PaneBar, PaneScroll, Search, Waiting } from "./parts";
import { PagePreview } from "./PostParts";
import { talkAbout } from "./talk";
import { projectFile, showProjectFile, showProjectPage } from "./viewer";

const SLASH = "/";
const stamp = (at: number) => formatStamp(at, prefs().timeFormat, sidebarNow());

type Shelved = { project: ThreadView; file: WorkstreamFileView; renaming: boolean; onRename: (path: string | null) => void; onOpen: () => void };

function removeAsked(project: ThreadView, file: WorkstreamFileView) {
  return confirmAndRun({
    title: file.folder ? t("files.project.removeFolder") : t("files.project.removeFile"),
    target: { icon: "folder", name: baseName(file.path) },
    body: file.folder ? t("files.project.removeFolderBody") : t("files.project.removeFileBody"),
    action: t("files.project.remove"),
    destructive: true,
    atOnce: true,
  }, () => removeFile(project, file.path));
}

function FileMenuItems(props: Shelved) {
  const subject = () => projectFile(props.project, props.file.file);
  const online = () => isOnline(props.project.envId);
  const { single, local } = untracked(() => ({ single: !props.file.folder, local: props.project.envId === LOCAL }));
  return (
    <>
      <MenuItem icon={props.file.pinned ? "unpin" : "pin"} label={props.file.pinned ? t("thread.unpin") : t("thread.pin")} disabled={!online()} testID="project-file-pin"
        onSelect={() => void reportAsync(pinFile(props.project, props.file.path, !props.file.pinned))} />
      <MenuItem icon="rename" label={t("more.rename")} disabled={!online()} testID="project-file-rename" onSelect={() => props.onRename(props.file.path)} />
      <If when={local}>
        <MenuItem icon="folder-open" label={desktopText("files.revealInFinder")} testID="project-file-reveal" onSelect={() => reveal(props.file.file)} />
      </If>
      <MenuSeparator />
      <If when={single}>
        <MenuItem icon="mention" label={t("files.addToChat")} testID="project-file-talk" onSelect={() => talkAbout(props.project, fileItem(props.file))} />
        <MenuItem icon="download" label={t("files.download")} testID="project-file-download" onSelect={() => void downloadFile(subject())} />
      </If>
      <MenuSeparator />
      <MenuItem icon="trash" destructive label={t("files.project.remove")} asks disabled={!online()} testID="project-file-remove" onSelect={() => void removeAsked(props.project, props.file)} />
    </>
  );
}

function FileMore(props: Shelved & { failure: FailureSlot }) {
  return (
    <Menu label={t("files.more")} align="end" failure={props.failure}
      trigger={<MenuIconTrigger icon="more" variant="row" testID={`project-file-more-${props.file.path}`} />}>
      <FileMenuItems {...props} />
    </Menu>
  );
}

function NameEditor(props: Shelved) {
  return (
    <InlineInput testID="project-file-name" value={baseName(props.file.path)} label={t("more.rename")} onDone={(value) => {
      props.onRename(null);
      const name = value?.trim();
      if (!name || name === baseName(props.file.path)) return;
      const folder = parentOf(props.file.path);
      void reportAsync(moveFile(props.project, props.file.path, folder ? `${folder}/${name}` : name));
    }} />
  );
}

function PageCard(props: Shelved) {
  const failure = failureSlot();
  const hold = rowHold();
  const covered = () => !isNarrow();
  return (
    <View class="group min-w-0 w-1/2 px-1.5 pb-3" testID={`project-page-${props.file.path}`}>
      <ContextMenu failure={failure} trigger={
        <Pressable shape="card" label={baseName(props.file.path)} testID={`project-page-open-${props.file.path}`} onPress={props.onOpen}>
          <View class={`w-full overflow-hidden border border-line-1 hover:border-line-2 ${corner.card}`}>
            <PagePreview subject={projectFile(props.project, props.file.file)} height={138} scale={0.4} />
          </View>
        </Pressable>
      }>
        <FileMenuItems {...props} />
      </ContextMenu>
      <View class="relative h-7 flex-row items-center gap-1 px-0.5 pt-1">
        <If when={!props.renaming} else={<NameEditor {...props} />}>
          <If when={props.file.pinned}><Icon name="pin" size={14} tone="3" /></If>
          <Txt lines={1} grow>{baseName(props.file.path).replace(/\.html?$/i, "")}</Txt>
          <FailureMark slot={failure} />
          <View class="shrink-0" classList={{ "group-hover:opacity-0 group-focus-within:opacity-0": covered(), "opacity-0": covered() && hold.pinned() }}>
            <Txt size="small" tone="4" lines={1} tabular>{stamp(props.file.modifiedAt)}</Txt>
          </View>
          <RowHold hold={hold}>
            <ControlRow height={24} place={covered() ? "overlay" : "flow"} class={covered() && !hold.pinned() ? "opacity-0 focus-within:opacity-100 group-hover:opacity-100" : ""}>
              <FileMore {...props} failure={failure} />
            </ControlRow>
          </RowHold>
        </If>
      </View>
    </View>
  );
}

function FileRow(props: Shelved & { found: boolean; count: number }) {
  const failure = failureSlot();
  const renaming = computed(() => props.renaming);
  const author = () => props.file.byUser ? t("files.project.byYou") : props.file.threadTitle ?? "";
  const detail = () => {
    const place = props.found && parentOf(props.file.path);
    const size = props.file.folder ? tn("files.project.items", props.count) : storageSize(props.file.sizeBytes);
    return joinDots([place || "", author(), size, isNarrow() ? stamp(props.file.modifiedAt) : ""].filter(Boolean));
  };
  return (
    <ContextMenu failure={failure} trigger={
      <ListItem testID={`project-file-${props.file.path}`} label={baseName(props.file.path)} tone="1"
        editor={renaming() ? <NameEditor {...props} /> : undefined}
        leading={props.file.folder ? <Icon name="folder" size={16} tone="3" /> : <FileIcon path={props.file.path} size={16} />}
        description={<Txt size="small" tone="3" lines={1}>{detail()}</Txt>}
        accessory={<FailureMark slot={failure} />}
        trailing={props.file.pinned ? <Icon name="pin" size={14} tone="3" /> : undefined}
        trailingLabel={<Txt size="small" tone="4" lines={1} tabular>{stamp(props.file.modifiedAt)}</Txt>}
        actionsOverlay
        actions={<FileMore {...props} failure={failure} />}
        onPress={props.onOpen} />
    }>
      <FileMenuItems {...props} />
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
  all: () => t("feed.filter.all"),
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
      <Pressable shape="card" label={props.title} testID={props.testID} onPress={props.onPress}>
        <View class={`h-25 w-full gap-1 overflow-hidden border border-line-1 px-3 py-2.5 hover:border-line-2 ${corner.card}`}>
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

type Shelving = { files: WorkstreamFileView[]; shelved: (file: WorkstreamFileView) => Shelved };

function ShelfItems(props: Shelving & { shelf: Shelf; found: boolean }) {
  const count = (path: string) => props.files.filter((file) => parentOf(file.path) === path).length;
  return (
    <>
      <If when={props.shelf.pages.length > 0}>
        <View class="w-full flex-row flex-wrap pt-0.5"><Each of={props.shelf.pages} key={(file) => file.path}>{(file) => <PageCard {...props.shelved(file())} />}</Each></View>
      </If>
      <Each of={props.shelf.rows} key={(file) => file.path}>{(file) => <FileRow {...props.shelved(file())} found={props.found} count={count(file().path)} />}</Each>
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
  const renaming = signal<string | null>(null);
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
      project: project(), file, renaming: renaming() === file.path, onRename: (path) => renaming.set(path),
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
        <PageTabs variant="bar" label={t("workstream.tab.files")} value={projectFilter(props.project, "files")} options={filters.map((value) => ({ value, label: filterLabels[value](), testID: `project-files-${value}` }))}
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
  const near = nearScroll();
  const filter = () => projectFilter(props.project, "files");
  const head = () => (
    <>
      <ShelfBar project={props.project} state={state} />
      <If when={state.refused()}>{(text) => <View class="px-4 py-2"><StatusLine status={errorStatus(text())} multiline /></View>}</If>
    </>
  );
  return (
    <NearContext.Provider value={near.step}>
      <View class="min-h-0 flex-1" testID="project-files" onFileDrop={(event) => { if (isOnline(props.project.envId)) void state.take(event); }}>
        <PaneScroll project={props.project} class="px-2.5 pb-6 pt-3" head={head()} onScroll={({ offset }) => near.scrolled(offset.y)}>
          <Waiting loaded={state.book().contentsLoaded} error={state.book().error}>
            <Filtered value={filter()} order={filters} class="flex-1">{(shown) => <ShelfView project={props.project} state={state} filter={shown} />}</Filtered>
          </Waiting>
        </PaneScroll>
      </View>
    </NearContext.Provider>
  );
}
