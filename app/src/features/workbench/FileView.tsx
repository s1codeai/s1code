import { effect, Scroll, signal, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { currentThread, workspaceFileRead, type FileTextView } from "../../store/client";
import { CodeView } from "../../ui/CodeView";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Markdown } from "../../ui/Markdown";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { copyText } from "../shell/feedback";
import { fileLineTarget } from "../shell/state";
import { addToChat } from "./actions";
import { openInEditor } from "./editors";
import { formatBytes } from "./fileTree";

const wrap = signal(false);
const rendered = signal(true);

export function FileView(props: { path: string; onEngaged: () => void }) {
  const view = signal<FileTextView | null>(null);
  const loading = signal(true);
  let serial = 0;
  effect(() => {
    const thread = currentThread();
    const path = props.path;
    if (!thread) return;
    untracked(() => {
      const token = ++serial;
      loading.set(true);
      workspaceFileRead(thread.threadId, path, thread.envId)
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
  const markdown = () => /\.(md|markdown|mdx)$/i.test(props.path);
  const crumbs = () => props.path.split("/");
  return (
    <View testID="file-viewer" class="min-h-0 flex-1 flex-col">
      <View class="h-10 shrink-0 flex-row items-center gap-1 border-b border-line-1 pl-3 pr-1.5">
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
        <If when={view() && !view()!.binary && !view()!.error ? view() : null}>
          {(value) => (
            <Txt size="small" tone="4" tabular>
              {formatBytes(value().sizeBytes)}
            </Txt>
          )}
        </If>
        <If when={markdown()}>
          <IconButton
            icon={rendered() ? "code" : "file"}
            size={26}
            iconSize={14}
            label={rendered() ? t("files.showSource") : t("files.showPreview")}
            tooltip={<Tip label={rendered() ? t("files.showSource") : t("files.showPreview")} placement="bottom" />}
            onPress={() => rendered.set(!rendered())}
            testID="file-markdown-toggle"
          />
        </If>
        <IconButton
          icon="menu"
          size={26}
          iconSize={14}
          selected={wrap()}
          label={t("files.wrap")}
          tooltip={<Tip label={t("files.wrap")} placement="bottom" />}
          onPress={() => wrap.set(!wrap())}
          testID="file-wrap"
        />
        <IconButton
          icon="copy"
          size={26}
          iconSize={14}
          label={t("files.copyContents")}
          tooltip={<Tip label={t("files.copyContents")} placement="bottom" />}
          disabled={!view() || view()!.binary}
          onPress={() => copyText(view()?.text ?? "")}
          testID="file-copy"
        />
        <IconButton
          icon="chat"
          size={26}
          iconSize={14}
          label={t("files.addToChat")}
          tooltip={<Tip label={t("files.addToChat")} placement="bottom" />}
          onPress={() => addToChat(`@${props.path}`)}
          testID="file-add-to-chat"
        />
        <IconButton
          icon="code"
          size={26}
          iconSize={14}
          label={t("files.openInEditor")}
          tooltip={<Tip label={t("files.openInEditor")} placement="bottom" />}
          onPress={() => {
            const thread = currentThread();
            if (thread) openInEditor(thread, undefined, props.path);
          }}
          testID="file-open-editor"
        />
      </View>
      <If
        when={loading() ? null : view()}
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
                when={markdown() && rendered()}
                else={<CodeView testID="file-text" text={value().text} path={props.path} wrap={wrap()} line={fileLineTarget(props.path)} onEngage={props.onEngaged} />}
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
