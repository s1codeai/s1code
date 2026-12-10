import { View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { currentEnvId } from "../../store/selection";
import { LOCAL, rootOf, settingsIn } from "../../store/session";
import { diffColors } from "../../ui/PatchView";
import { ReviewPanel } from "../../ui/ReviewPanel";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { activeWorkbenchPane, openWorkbench, selectedFile } from "../../shared/panes";
import { requestDiffScope } from "../workbench/diff";
import { relativePath } from "./paths";
import { Footer, turnHover } from "./Footer";
import type { FileChange, TurnFooter } from "./rows";
import { scopedTestId, ThreadScopeContext } from "./scope";

export function DiffCounts(props: { added: number; removed: number; showZero?: boolean; envId?: string | null }) {
  const colors = () => diffColors[settingsIn(props.envId ?? currentEnvId() ?? LOCAL).diff.colorScheme];
  return (
    <View class="shrink-0 flex-row gap-[5px]">
      <If when={props.showZero || props.added > 0 || props.removed === 0}>
        <Txt tone={props.added === 0 ? "4" : colors().added.tone} tabular>
          {t("diff.added", { count: props.added })}
        </Txt>
      </If>
      <If when={props.showZero || props.removed > 0}>
        <Txt tone={props.removed === 0 ? "4" : colors().removed.tone} tabular>
          {t("diff.removed", { count: props.removed })}
        </Txt>
      </If>
    </View>
  );
}

function FileRow(props: { file: FileChange; turnId: string; testID?: string }) {
  const scope = ThreadScopeContext();
  const root = () => rootOf(scope.thread());
  const selected = () => activeWorkbenchPane()?.kind === "changes" && selectedFile() === props.file.path;
  return (
    <Pressable
      shape="row"
      testID={props.testID}
      label={relativePath(props.file.path, root())}
      selected={selected()}
      onPress={() => {
        requestDiffScope("turn", props.turnId);
        openWorkbench("changes", props.file.path);
      }}
    >
      <View class="h-7 flex-row items-center gap-2 px-[7px]">
        <Txt tone={selected() ? "1" : "2"} hoverTone="1" lines={1} grow>
          {relativePath(props.file.path, root())}
        </Txt>
        <DiffCounts added={props.file.added} removed={props.file.removed} envId={scope.envId()} />
      </View>
    </Pressable>
  );
}

export function FileList(props: { files: FileChange[]; turnId: string; footer?: TurnFooter }) {
  const scope = ThreadScopeContext();
  return (
    <View class="w-full gap-1" {...turnHover(scope, () => props.turnId)}>
      <ReviewPanel
        title={tn("thread.filesChanged", props.files.length)}
        testID={scopedTestId(scope, "file-list")}
        trailing={
          <Pressable shape="inline" label={t("thread.review")} onPress={() => {
            requestDiffScope("turn", props.turnId);
            openWorkbench("changes", props.files[0]?.path);
          }} testID={scopedTestId(scope, "review-files")}>
            <Txt tone="2" hoverTone="1">{t("thread.review")}</Txt>
          </Pressable>
        }
      >
        <Each of={props.files} key={(file) => file.path}>
          {(file) => <FileRow file={file()} turnId={props.turnId} testID={scopedTestId(scope, `file-${file().path}`)} />}
        </Each>
      </ReviewPanel>
      <If when={props.footer}>
        {(footer) => <Footer itemId={footer().itemId} endedAt={footer().endedAt} />}
      </If>
    </View>
  );
}
