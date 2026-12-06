import { effect, Scroll, signal, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { currentThread } from "../../store/selection";
import { rootOf } from "../../store/session";
import { workspaceFileRead } from "../../store/threads";
import type { FileTextView } from "../../store/types";
import { CodeView } from "../../ui/CodeView";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Markdown } from "../../ui/Markdown";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { copyText } from "../../shared/feedback";
import { fileLineTarget } from "../../shared/panes";
import { SelectionMenu } from "./SelectionMenu";
import { fileRecord, mentionRecord, type SelectionRecord } from "./selection";
import { trackSelection } from "./selectionState";
import { openInEditor } from "./editors";
import { formatBytes } from "./fileTree";

const wrap = signal(false);
const rendered = signal(true);

export type FileDoc = {
  view: () => FileTextView | null;
  loading: () => boolean;
  selectedRange: () => { start: number; end: number } | null;
  selection: () => SelectionRecord | null;
  select: (start: number, end: number) => void;
  clearSelection: () => void;
};

export function loadFile(path: () => string | null): FileDoc {
  const view = signal<FileTextView | null>(null);
  const loading = signal(true);
  const range = signal<{ start: number; end: number } | null>(null);
  const selection = () => {
    const selected = range();
    const value = view();
    const target = path();
    return selected && value && target && !(isMarkdown(target) && rendered())
      ? fileRecord(target, value.text, selected.start, selected.end)
      : null;
  };
  trackSelection(() => `file:${path() ?? ""}`, selection);
  let serial = 0;
  effect(() => {
    const thread = currentThread();
    const target = path();
    if (!thread || target === null) return;
    untracked(() => {
      const token = ++serial;
      loading.set(true);
      range.set(null);
      workspaceFileRead(thread.threadId, target, thread.envId)
        .then((result) => {
          if (token !== serial) return;
          view.set(result);
          loading.set(false);
        })
        .catch(() => {
          if (token === serial) loading.set(false);
        });
    });
  });
  return {
    view: () => view(),
    loading: () => loading(),
    selectedRange: () => range(),
    selection,
    select: (start, end) => range.set({ start, end }),
    clearSelection: () => range.set(null),
  };
}

const isMarkdown = (path: string) => /\.(md|markdown|mdx)$/i.test(path);

export function FileCrumbs(props: { path: string }) {
  const crumbs = () => props.path.split("/");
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
  const root = () => rootOf(currentThread()) ?? "";
  const selectionDescription = () => {
    const range = props.doc.selectedRange();
    if (!range) return undefined;
    const start = range.start + 1;
    const end = range.end + 1;
    return start === end ? t("files.selectedLine", { start }) : t("files.selectedLines", { start, end });
  };
  return (
    <>
      <If when={isMarkdown(props.path)}>
        <IconButton
          icon={rendered() ? "code" : "file"}
          size={28}
          iconSize={14}
          label={rendered() ? t("files.showSource") : t("files.showPreview")}
          tooltip={<Tip label={rendered() ? t("files.showSource") : t("files.showPreview")} placement="bottom" />}
          onPress={() => { props.doc.clearSelection(); rendered.set(!rendered()); }}
          testID="file-markdown-toggle"
        />
      </If>
      <Menu
        label={t("files.more")}
        align="end"
        testID="file-more"
        trigger={<MenuIconTrigger icon="more" iconSize={14} label={t("files.more")} description={selectionDescription()} testID="file-more-trigger" />}
      >
        <If when={readable()}>
          {(value) => <MenuItem label={formatBytes(value().sizeBytes)} disabled />}
        </If>
        <MenuItem label={t("files.wrap")} checkable checked={wrap()} testID="file-wrap" onSelect={() => wrap.set(!wrap())} />
        <MenuSeparator />
        <MenuItem label={t("files.copyContents")} disabled={!readable()} testID="file-copy" onSelect={() => copyText(props.doc.view()?.text ?? "")} />
        <MenuItem label={t("files.copyPath")} onSelect={() => copyText(root() ? `${root()}/${props.path}` : props.path)} />
        <MenuItem label={t("files.copyRelativePath")} onSelect={() => copyText(props.path)} />
        <MenuSeparator />
        <SelectionMenu record={() => props.doc.selection() ?? mentionRecord(props.path)} testID="file" />
        <MenuItem
          label={t("files.openInEditor")}
          testID="file-open-editor"
          onSelect={() => {
            const thread = currentThread();
            if (thread) openInEditor(thread, undefined, props.path);
          }}
        />
        <MenuItem
          label={t("files.revealInFinder")}
          onSelect={() => {
            const thread = currentThread();
            if (thread) openInEditor(thread, "finder", props.path);
          }}
        />
      </Menu>
    </>
  );
}

export function FileBody(props: { path: string; doc: FileDoc }) {
  return (
    <View testID="file-viewer" class="min-h-0 flex-1 flex-col">
      <If
        when={props.doc.loading() ? null : props.doc.view()}
        else={
          <View class="p-3">
            <Txt size="small" tone="3">
              {t("files.loading")}
            </Txt>
          </View>
        }
      >
        {(value) => (
          <If
            when={!value().error}
            else={
              <View class="p-3">
                <Txt size="small" tone="3" testID="file-read-error">
                  {t("files.readFailed")}
                </Txt>
              </View>
            }
          >
            <If
              when={!value().binary}
              else={
                <View class="p-3">
                  <Txt size="small" tone="3" testID="file-binary">
                    {t("files.binaryBody")}
                  </Txt>
                </View>
              }
            >
              <If
                when={isMarkdown(props.path) && rendered()}
                else={
                  <CodeView
                    testID="file-text"
                    text={value().text}
                    path={props.path}
                    wrap={wrap()}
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
                <Scroll class="min-h-0 flex-1" contentClass="px-5 py-4" testID="file-markdown">
                  <Markdown text={value().text} />
                </Scroll>
              </If>
              <If when={value().truncated}>
                <View class="shrink-0 border-t border-line-1 px-3 py-2">
                  <Txt size="small" tone="4">
                    {t("files.truncated")}
                  </Txt>
                </View>
              </If>
            </If>
          </If>
        )}
      </If>
    </View>
  );
}
