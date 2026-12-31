import { computed, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { desktopText } from "../../i18n/locale";
import { currentEnvId, currentThread, currentThreadId } from "../../store/selection";
import { fileKind, fileText, type WorkspaceSubject } from "../../store/assets";
import { CloudOnly, DownloadButton, FilePreview } from "../thread/openFile";
import { FileMarkdown, MarkdownToggle } from "../thread/FileMarkdown";
import { rootOf } from "../../store/session";
import type { FailureCode, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { CodeView } from "../../ui/CodeView";
import { Icon } from "../../ui/Icon";
import { ResultPane } from "../../ui/Result";
import { FileIcon } from "../../ui/FileIcon";
import { ChoiceItem, Menu, MenuIconTrigger, MenuItem, MenuSeparator, SubMenu } from "../../ui/Menu";
import { PanelNote } from "../../ui/PanelBar";
import { SkeletonBar } from "../../ui/Skeleton";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { CopyMenu } from "../../shared/CopyMenu";
import { copyFeedback } from "../../shared/feedback";
import { failureText } from "../../shared/failures";
import { clearFileLine, fileLineTarget, recentFiles } from "../../shared/panes";
import { compactPaths } from "../thread/paths";
import { canOpenEditor, openInEditor, hasFileManager } from "./editors";
import { fileLineNumbers, fileWrap, isMarkdown, markdownRendered, type FileDoc } from "./files";
import { formatBytes } from "./fileTree";
import { FileMenu, FilePlaceItems, FileUseItems } from "./FileItems";
import { recordActions, TextItems } from "./SelectionMenu";
import { mentionRecord } from "./selection";

export function workspaceFile(path: string): WorkspaceSubject {
  return { kind: "workspace", envId: currentEnvId() ?? "", threadId: currentThreadId(), path };
}

export function FileCrumbs(props: { path: string; doc: FileDoc }) {
  const crumbs = () => props.path.replace(/^\//, "").split("/");
  const size = () => {
    const file = props.doc.view();
    return file && !file.error ? formatBytes(file.sizeBytes) : undefined;
  };
  return (
    <FileMenu class="min-w-0 shrink" subject={workspaceFile(props.path)} trigger={
      <View class="min-w-0 flex-row items-center gap-1" testID="file-viewer-path" tooltip={<Tip label={props.path} detail={size()} />}>
        <Each of={crumbs()}>
          {(part, index) => (
            <>
              <If when={index() > 0}>
                <Icon name="chevron-right" size={12} tone="4" />
              </If>
              <Txt size="small" tone={index() === crumbs().length - 1 ? "1" : "3"} lines={1} shrink={index() < crumbs().length - 1}>
                {part()}
              </Txt>
            </>
          )}
        </Each>
      </View>
    } />
  );
}

export function FileActions(props: { path: string; doc: FileDoc }) {
  return (
    <>
      <DownloadButton subject={workspaceFile(props.path)} testID="file-download" />
      <If when={isMarkdown(props.path)}>
        <MarkdownToggle onToggle={props.doc.clearSelection} />
      </If>
    </>
  );
}

function RecentItems(props: { path: string | null; onOpen: (path: string) => void }) {
  const recents = untracked(() => recentFiles().filter((path) => path !== props.path));
  const names = compactPaths(recents);
  return (
    <If when={recents.length > 0}>
      <SubMenu icon="history" label={t("files.recents")} testID="file-recents">
        <Each of={recents}>
          {(path) => <ChoiceItem leading={<FileIcon path={path()} />} label={names.get(path()) ?? path()} testID={`file-recent-${path()}`} onSelect={() => props.onOpen(path())} />}
        </Each>
      </SubMenu>
    </If>
  );
}

function RootItems(props: { thread: ThreadView }) {
  const { editor, manager } = untracked(() => ({ editor: canOpenEditor(props.thread), manager: hasFileManager(props.thread) }));
  return (
    <>
      <If when={editor}>
        <MenuItem icon="code" label={t("files.openInEditor")} testID="file-open-editor" onSelect={() => openInEditor(props.thread)} />
      </If>
      <If when={manager}>
        <MenuItem icon="folder-open" label={desktopText("files.revealInFinder")} testID="file-reveal" onSelect={() => openInEditor(props.thread, "finder")} />
      </If>
    </>
  );
}

export function FileMoreMenu(props: { thread: ThreadView; path: string | null; doc: FileDoc; onOpen: (path: string) => void }) {
  const selectionDescription = () => {
    const range = props.doc.selectedRange();
    if (!range) return undefined;
    const start = range.start + 1;
    const end = range.end + 1;
    return start === end ? t("files.selectedLine", { start }) : t("files.selectedLines", { start, end });
  };
  return (
    <Menu
      label={t("files.more")}
      align="end"
      trigger={<MenuIconTrigger icon="more" size="small" label={t("files.more")} description={selectionDescription()} testID="file-more-trigger" />}
    >
      <If when={props.path} else={
        <>
          <RootItems thread={props.thread} />
          <RecentItems path={null} onOpen={props.onOpen} />
          <MenuSeparator />
          <CopyMenu entries={[{ what: "path", text: () => rootOf(props.thread) ?? "" }]} />
        </>
      }>
        {(path) => (
          <>
            <FilePlaceItems subject={workspaceFile(path())} />
            <RecentItems path={path()} onOpen={props.onOpen} />
            <MenuSeparator />
            <FileUseItems subject={workspaceFile(path())} record={props.doc.selection} />
            <MenuSeparator />
            <SubMenu icon="preferences" label={t("menu.show")} testID="file-show">
              <ChoiceItem label={t("menu.lineNumbers")} many checked={fileLineNumbers()} testID="file-line-numbers"
                onSelect={() => fileLineNumbers.set(!fileLineNumbers())} />
              <ChoiceItem label={t("files.wrap")} many checked={fileWrap()} testID="file-wrap"
                onSelect={() => fileWrap.set(!fileWrap())} />
            </SubMenu>
          </>
        )}
      </If>
    </Menu>
  );
}

function readFailure(code: FailureCode | null | undefined): string {
  if (code === "notFound") return t("files.missing");
  if (code === "insufficientScope") return failureText(code);
  return t("files.readFailed");
}

const skeletonLines = ["w-3/5", "w-4/5", "w-2/5"];

export function FilePanelLoading(props: { label: string; testID: string }) {
  return (
    <View testID={props.testID} role="progressbar" accessibilityLabel={props.label} class="shrink-0">
      <View class="h-8 justify-center border-b border-line-1 px-4">
        <SkeletonBar class="h-2.5 w-28" />
      </View>
      <View class="gap-2.5 px-4 py-3">
        <Each of={skeletonLines}>{(width) => (
          <View class="flex-row items-center gap-3">
            <SkeletonBar fill="soft" class="h-2.5 w-4" />
            <SkeletonBar fill="soft" class={`h-2.5 ${width()}`} />
          </View>
        )}</Each>
      </View>
      <View class="h-8 justify-center border-y border-line-1 px-4">
        <SkeletonBar class="h-2.5 w-20" />
      </View>
    </View>
  );
}

export function FilePanelError(props: { text: string; testID: string; retryID: string; retry?: () => void; retrying?: boolean }) {
  return (
    <PanelNote centered text={props.text} testID={props.testID}>
      <If when={props.retry}>{(retry) => (
        <View class="mt-2">
          <Button testID={props.retryID} label={t("files.retry")} onPress={retry()} disabled={props.retrying} />
        </View>
      )}</If>
    </PanelNote>
  );
}

export function FileBody(props: { path: string; doc: FileDoc }) {
  const subject = computed(() => workspaceFile(props.path));
  const preview = () => fileKind(subject()) !== "text" || props.doc.view()?.binary;
  return (
    <View testID="file-viewer" class="relative min-h-0 flex-1 flex-col">
      <If when={preview()} else={<TextFileBody path={props.path} doc={props.doc} />}>
        <ResultPane scope={JSON.stringify(subject())} copier={copyFeedback}>
          <FilePreview subject={subject()} binary={props.doc.view()?.binary} />
        </ResultPane>
      </If>
    </View>
  );
}

function TextFileBody(props: { path: string; doc: FileDoc }) {
  const place = () => JSON.stringify([currentEnvId(), currentThreadId(), props.path]);
  const ready = () => {
    const current = props.doc.view();
    return current?.error ? null : current;
  };
  return (
    <View class="min-h-0 flex-1 flex-col">
      <If when={ready() && props.doc.failed()}>
        <View class="shrink-0 flex-row items-center gap-2 px-4 py-1" testID="file-refresh-failed">
          <Txt tone="warning" size="small" shrink>{t("files.refreshFailed")}</Txt>
          <Button size="small" label={t("files.retry")} testID="file-refresh-retry" onPress={props.doc.retry} disabled={props.doc.loading()} />
        </View>
      </If>
      <If
        when={ready()}
        else={
          <If when={props.doc.loading()} else={
            <If when={props.doc.view()?.error === "notFound" ? currentThread()?.cloudUrl : undefined} else={
              <FilePanelError text={readFailure(props.doc.view()?.error)} testID="file-read-error" retryID="file-read-retry" retry={props.doc.retry} />
            }>
              {(page) => <CloudOnly page={page()} />}
            </If>
          }>
            <FilePanelLoading testID="file-loading" label={t("files.loading")} />
          </If>
        }
      >
        {(value) => (
          <>
            <Each of={[place()]} key={(key) => key}>
              {(key) => (
                <If
                  when={isMarkdown(props.path) && markdownRendered()}
                  else={
                    <CodeView
                      testID="file-text"
                      text={value().text}
                      path={props.path}
                      place={key()}
                      wrap={fileWrap()}
                      lineNumbers={fileLineNumbers()}
                      line={fileLineTarget(props.path)}
                      onLineShown={() => clearFileLine(props.path)}
                      onLinePress={(line) => props.doc.select(line, line)}
                      menu={(selected) => (
                        <TextItems selected={selected} whole={async () => (value().truncated ? fileText(workspaceFile(props.path)) : { text: value().text })} {...recordActions(() => props.doc.selection() ?? mentionRecord(props.path))} testID="file-text" />
                      )}
                      onSelectionChange={(selection) => {
                        if (!selection) return props.doc.clearSelection();
                        const { anchor, head } = selection;
                        if (anchor.line === head.line && anchor.column === head.column) return props.doc.clearSelection();
                        const first = anchor.line <= head.line ? anchor : head;
                        const last = anchor.line <= head.line ? head : anchor;
                        const end = last.line > first.line && last.column === 0 ? last.line - 1 : last.line;
                        props.doc.select(first.line, end);
                      }}
                    />
                  }
                >
                  <ResultPane scope={key()} copier={copyFeedback}>
                    <FileMarkdown text={value().text} place={key()} envId={currentEnvId()} threadId={currentThreadId()} path={props.path} />
                  </ResultPane>
                </If>
              )}
            </Each>
            <If when={value().truncated}>
              <View class="shrink-0 border-t border-line-1 px-4 py-2">
                <Txt size="small" tone="4">
                  {t("files.truncated")}
                </Txt>
              </View>
            </If>
          </>
        )}
      </If>
    </View>
  );
}
