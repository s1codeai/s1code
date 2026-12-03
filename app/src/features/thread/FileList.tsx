import { View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { projectOf } from "../../store/client";
import { ReviewPanel } from "../../ui/ReviewPanel";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { activeWorkbenchPane, openWorkbench, selectedFile } from "../shell/state";
import { requestDiffScope } from "../workbench/DiffPanel";
import { relativePath } from "./paths";
import type { FileChange } from "./rows";
import { scopedTestId, ThreadScopeContext } from "./scope";

export function DiffCounts(props: { added: number; removed: number }) {
  return (
    <View class="shrink-0 flex-row gap-[5px]">
      <If when={props.added > 0 || props.removed === 0}>
        <Txt tone="success" tabular>
          {t("diff.added", { count: props.added })}
        </Txt>
      </If>
      <If when={props.removed > 0}>
        <Txt tone="destructive" tabular>
          {t("diff.removed", { count: props.removed })}
        </Txt>
      </If>
    </View>
  );
}

export function FileRow(props: { file: FileChange; testID?: string }) {
  const scope = ThreadScopeContext();
  const root = () => projectOf(scope.thread())?.workspaceRoot;
  const selected = () => activeWorkbenchPane()?.kind === "changes" && selectedFile() === props.file.path;
  return (
    <Pressable
      shape="row"
      testID={props.testID}
      label={relativePath(props.file.path, root())}
      selected={selected()}
      onPress={() => {
        requestDiffScope("turn");
        openWorkbench("changes", props.file.path);
      }}
    >
      <View class="h-7 flex-row items-center gap-2 px-[7px]">
        <Txt tone={selected() ? "1" : "2"} hoverTone="1" lines={1} grow>
          {relativePath(props.file.path, root())}
        </Txt>
        <DiffCounts added={props.file.added} removed={props.file.removed} />
      </View>
    </Pressable>
  );
}

export function FileList(props: { files: FileChange[] }) {
  const scope = ThreadScopeContext();
  return (
    <ReviewPanel
      title={tn("thread.filesChanged", props.files.length)}
      testID={scopedTestId(scope, "file-list")}
      trailing={
        <Pressable shape="inline" label={t("thread.review")} onPress={() => {
          requestDiffScope("turn");
          openWorkbench("changes", props.files[0]?.path);
        }} testID={scopedTestId(scope, "review-files")}>
          <Txt tone="2" hoverTone="1">{t("thread.review")}</Txt>
        </Pressable>
      }
    >
      <Each of={props.files} key={(file) => file.path}>
        {(file) => <FileRow file={file()} testID={scopedTestId(scope, `file-${file().path}`)} />}
      </Each>
    </ReviewPanel>
  );
}
