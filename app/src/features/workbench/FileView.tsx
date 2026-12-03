import { effect, Scroll, signal, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { currentThread, projectOf, workspaceFileRead, type FileTextView } from "../../store/client";
import { CodeView } from "../../ui/CodeView";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Markdown } from "../../ui/Markdown";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { copyText } from "../shell/feedback";
import { fileLineTarget } from "../shell/state";
import { addToChat } from "./actions";
import { openInEditor } from "./editors";
import { formatBytes } from "./fileTree";

const wrap = signal(false);
const rendered = signal(true);

export type FileDoc = { view: () => FileTextView | null; loading: () => boolean };

export function loadFile(path: () => string | null): FileDoc {
  const view = signal<FileTextView | null>(null);
  const loading = signal(true);
  let serial = 0;
  effect(() => {
    const thread = currentThread();
    const target = path();
    if (!thread || target === null) return;
    untracked(() => {
      const token = ++serial;
      loading.set(true);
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
  return { view: () => view(), loading: () => loading() };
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
  const root = () => projectOf(currentThread())?.workspaceRoot ?? "";
  return (
    <>
      <If when={isMarkdown(props.path)}>
        <IconButton
          icon={rendered() ? "code" : "file"}
          size={28}
          iconSize={14}
          label={rendered() ? t("files.showSource") : t("files.showPreview")}
          tooltip={<Tip label={rendered() ? t("files.showSource") : t("files.showPreview")} placement="bottom" />}
          onPress={() => rendered.set(!rendered())}
          testID="file-markdown-toggle"
        />
      </If>
      <Menu label={t("files.more")} align="end" testID="file-more" trigger={<MenuIconTrigger icon="more" iconSize={14} testID="file-more-trigger" />}>
        <If when={readable()}>
          {(value) => <MenuItem label={formatBytes(value().sizeBytes)} disabled />}
        </If>
        <MenuItem label={t("files.wrap")} checkable checked={wrap()} testID="file-wrap" onSelect={() => wrap.set(!wrap())} />
        <MenuSeparator />
        <MenuItem label={t("files.copyContents")} disabled={!readable()} testID="file-copy" onSelect={() => copyText(props.doc.view()?.text ?? "")} />
        <MenuItem label={t("files.copyPath")} onSelect={() => copyText(root() ? `${root()}/${props.path}` : props.path)} />
        <MenuItem label={t("files.copyRelativePath")} onSelect={() => copyText(props.path)} />
        <MenuSeparator />
        <MenuItem label={t("files.addToChat")} testID="file-add-to-chat" onSelect={() => addToChat(`@${props.path}`)} />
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
                else={<CodeView testID="file-text" text={value().text} path={props.path} wrap={wrap()} line={fileLineTarget(props.path)} />}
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
