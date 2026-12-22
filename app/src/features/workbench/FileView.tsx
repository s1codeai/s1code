import { computed, Scroll, View } from "nsh";
import { t } from "nsh/i18n";
import { desktopText } from "../../i18n/locale";
import { currentEnvId, currentThread, currentThreadId } from "../../store/selection";
import { fileKind, type WorkspaceSubject } from "../../store/assets";
import { DownloadButton, FilePreview } from "../thread/openFile";
import { absolutePath, isHostPath } from "../../store/session";
import { Button } from "../../ui/Button";
import { CodeView } from "../../ui/CodeView";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { ResultPane } from "../../ui/Result";
import { Markdown } from "../../ui/Markdown";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { PanelNote } from "../../ui/PanelBar";
import { SkeletonBar } from "../../ui/Skeleton";
import { Txt } from "../../ui/Txt";
import { threadImageResolver } from "../thread/images";
import { copyFeedback, copyText } from "../../shared/feedback";
import { fileLineTarget } from "../../shared/panes";
import { canOpenEditor, openInEditor, hasFileManager } from "./editors";
import { fileWrap, isMarkdown, markdownRendered, type FileDoc } from "./files";
import { formatBytes } from "./fileTree";
import { SelectionMenu } from "./SelectionMenu";
import { mentionRecord } from "./selection";
import { scrollbarTheme } from "../../ui/scrollbar";

export function workspaceFile(path: string): WorkspaceSubject {
  return { kind: "workspace", envId: currentEnvId() ?? "", threadId: currentThreadId(), path };
}

export function FileCrumbs(props: { path: string }) {
  const crumbs = () => props.path.replace(/^\//, "").split("/");
  return (
    <View class="min-w-0 flex-1 flex-row items-center gap-1" testID="file-viewer-path">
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
  );
}

export function FileActions(props: { path: string; doc: FileDoc }) {
  const readable = () => {
    const value = props.doc.view();
    return value && !value.binary && !value.error ? value : null;
  };
  const selectionDescription = () => {
    const range = props.doc.selectedRange();
    if (!range) return undefined;
    const start = range.start + 1;
    const end = range.end + 1;
    return start === end ? t("files.selectedLine", { start }) : t("files.selectedLines", { start, end });
  };
  return (
    <>
      <DownloadButton subject={workspaceFile(props.path)} testID="file-download" />
      <If when={isMarkdown(props.path)}>
        <IconButton
          icon={markdownRendered() ? "code" : "file"}
          size={24}
          iconSize={14}
          label={markdownRendered() ? t("files.showSource") : t("files.showPreview")}
          tip
          onPress={() => { props.doc.clearSelection(); markdownRendered.set(!markdownRendered()); }}
          testID="file-markdown-toggle"
        />
      </If>
      <Menu
        label={t("files.more")}
        align="end"
        trigger={<MenuIconTrigger icon="more" size={24} iconSize={14} label={t("files.more")} description={selectionDescription()} testID="file-more-trigger" />}
      >
        <If when={readable()}>
          {(value) => <MenuItem label={formatBytes(value().sizeBytes)} disabled />}
        </If>
        <MenuItem label={t("files.wrap")} checkable checked={fileWrap()} testID="file-wrap" onSelect={() => fileWrap.set(!fileWrap())} />
        <MenuSeparator />
        <MenuItem label={t("files.copyContents")} disabled={!readable()} testID="file-copy" onSelect={() => copyText(props.doc.view()?.text ?? "", "contents")} />
        <MenuItem label={t("files.copyPath")} onSelect={() => copyText(absolutePath(currentThread(), props.path), "path")} />
        <If when={!isHostPath(props.path)}>
          <MenuItem label={t("files.copyRelativePath")} onSelect={() => copyText(props.path, "relativePath")} />
        </If>
        <MenuSeparator />
        <SelectionMenu record={() => props.doc.selection() ?? mentionRecord(props.path)} testID="file" />
        <If when={canOpenEditor(currentThread())}>
          <MenuItem
            label={t("files.openInEditor")}
            testID="file-open-editor"
            onSelect={() => {
              const thread = currentThread();
              if (thread) openInEditor(thread, undefined, props.path);
            }}
          />
        </If>
        <If when={hasFileManager(currentThread())}>
          <MenuItem
            label={desktopText("files.revealInFinder")}
            onSelect={() => {
              const thread = currentThread();
              if (thread) openInEditor(thread, "finder", props.path);
            }}
          />
        </If>
      </Menu>
    </>
  );
}

const skeletonLines = ["w-3/5", "w-4/5", "w-2/5"];

export function FilePanelLoading(props: { label: string; testID: string }) {
  return (
    <View testID={props.testID} role="progressbar" accessibilityLabel={props.label} class="shrink-0">
      <View class="h-8 justify-center border-b border-line-1 px-3">
        <SkeletonBar class="h-2.5 w-28" />
      </View>
      <View class="gap-2.5 px-3 py-3">
        <Each of={skeletonLines}>{(width) => (
          <View class="flex-row items-center gap-3">
            <SkeletonBar fill="soft" class="h-2.5 w-4" />
            <SkeletonBar fill="soft" class={`h-2.5 ${width()}`} />
          </View>
        )}</Each>
      </View>
      <View class="h-8 justify-center border-y border-line-1 px-3">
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
  const ready = () => {
    const current = props.doc.view();
    return current?.error ? null : current;
  };
  return (
    <View class="min-h-0 flex-1 flex-col">
      <If when={ready() && props.doc.failed()}>
        <View class="shrink-0 flex-row items-center gap-2 px-3 py-1" testID="file-refresh-failed">
          <Txt tone="warning" size="small" shrink>{t("files.refreshFailed")}</Txt>
          <Button size="small" label={t("files.retry")} testID="file-refresh-retry" onPress={props.doc.retry} disabled={props.doc.loading()} />
        </View>
      </If>
      <If
        when={ready()}
        else={
          <If when={props.doc.loading()} else={
            <FilePanelError text={t("files.readFailed")} testID="file-read-error" retryID="file-read-retry" retry={props.doc.retry} />
          }>
            <FilePanelLoading testID="file-loading" label={t("files.loading")} />
          </If>
        }
      >
        {(value) => (
          <>
            <If
              when={isMarkdown(props.path) && markdownRendered()}
              else={
                <CodeView
                  testID="file-text"
                  text={value().text}
                  path={props.path}
                  wrap={fileWrap()}
                  line={fileLineTarget(props.path)}
                  onLinePress={(line) => props.doc.select(line, line)}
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
              <ResultPane scope={JSON.stringify([currentEnvId(), currentThreadId(), props.path])} copier={copyFeedback}>
                <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 flex-1" contentClass="px-5 py-4" testID="file-markdown">
                  <Markdown windowed text={value().text} resolveImage={threadImageResolver(currentEnvId(), currentThreadId(), props.path.split("/").slice(0, -1).join("/"))} />
                </Scroll>
              </ResultPane>
            </If>
            <If when={value().truncated}>
              <View class="shrink-0 border-t border-line-1 px-3 py-2">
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
