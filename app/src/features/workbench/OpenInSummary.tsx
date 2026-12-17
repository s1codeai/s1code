import { View } from "nsh";
import { t } from "nsh/i18n";
import { desktopText } from "../../i18n/locale";
import { connectionDetail } from "../../shared/connection";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { copyText } from "../../shared/feedback";
import { detailsRowVisible } from "../../shared/layout";
import { environmentName, shortPath, workspaceName } from "../../shared/names";
import { environmentOf, isOnline, isScratchThread, LOCAL, projectOf, rootOf } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Txt } from "../../ui/Txt";
import { SummaryBody, SummaryDivider, SummaryIcon, SummaryItem, SummaryLine } from "./DetailsParts";
import { canOpenEditor, editorChoicesFor, editorLabel, editorsLoading, hasFileManager, openInEditor, opensLocally, preferredEditorFor } from "./editors";
import { availableCheckout } from "./git";

export function environmentLabel(thread: ThreadView) {
  return thread.envId === LOCAL ? desktopText("details.thisMac") : environmentName(environmentOf(thread.envId), thread.envId);
}

export const opensInEditor = (thread: ThreadView) =>
  detailsRowVisible("editor") && availableCheckout(thread) !== undefined && canOpenEditor(thread);

export const offersEditor = (thread: ThreadView) =>
  opensInEditor(thread) || (detailsRowVisible("editor") && opensLocally(thread) && editorsLoading());

export function branchOf(thread: ThreadView) {
  return thread.gitStatus ? thread.gitStatus.branch ?? t("envbar.detached") : thread.branch;
}

export function syncText(thread: ThreadView, compact = false): string {
  const status = thread.gitStatus;
  if (!status || (!compact && !status.hasUpstream)) return "";
  return [
    (!compact || status.ahead > 0) && t("envbar.gitAhead", { count: status.ahead }),
    (!compact || status.behind > 0) && t("envbar.gitBehind", { count: status.behind }),
  ].filter(Boolean).join(" ");
}

export function OpenInSummary(props: { thread: ThreadView }) {
  const editors = () => opensInEditor(props.thread) ? editorChoicesFor(props.thread) : [];
  const preferred = () => preferredEditorFor(props.thread)?.kind;
  const checkout = () => availableCheckout(props.thread);
  const manager = () => hasFileManager(props.thread) && checkout() !== undefined;
  return (
    <SummaryBody testID="environment-summary">
      <Each of={editors()} key={(editor) => editor.kind}>
        {(editor) => (
          <SummaryItem label={t("details.openIn", { editor: editorLabel(editor().kind) })}
            testID={editor().kind === preferred() ? "details-editor" : `details-editor-${editor().kind}`}
            onPress={() => openInEditor(props.thread, editor().kind, undefined, true)}>
            <SummaryIcon><Icon name="code" size={14} tone="3" /></SummaryIcon>
            <Txt grow lines={1}>{editorLabel(editor().kind)}</Txt>
            <If when={editor().kind === preferred()}><Icon name="check" size={12} tone="2" /></If>
          </SummaryItem>
        )}
      </Each>
      <If when={manager()}>
        <SummaryItem label={editorLabel("finder")} testID="details-location-reveal" onPress={() => openInEditor(props.thread, "finder")}>
          <SummaryIcon><Icon name="folder" size={14} tone="3" /></SummaryIcon>
          <Txt grow lines={1}>{editorLabel("finder")}</Txt>
        </SummaryItem>
      </If>
      <If when={editors().length > 0 || manager()}><SummaryDivider /></If>
      <If when={!isOnline(props.thread.envId)}>
        <SummaryLine testID="details-environment-offline">
          <SummaryIcon><EnvIndicator envId={props.thread.envId} size={14} /></SummaryIcon>
          <Txt size="small" tone="warning" grow lines={1}>{connectionDetail(environmentOf(props.thread.envId))}</Txt>
        </SummaryLine>
      </If>
      <If when={isScratchThread(props.thread) ? undefined : rootOf(props.thread)} else={
        <SummaryLine>
          <SummaryIcon><Icon name="folder-open" size={14} tone="3" /></SummaryIcon>
          <Txt size="small" tone="3" grow lines={1}>{workspaceName(projectOf(props.thread))}</Txt>
        </SummaryLine>
      }>
        {(path) => (
          <SummaryLine>
            <SummaryIcon><Icon name="folder-open" size={14} tone="3" /></SummaryIcon>
            <View class="min-w-0 flex-1"><Txt size="small" tone="2" lines={1} middle>{shortPath(path())}</Txt></View>
            <If when={checkout()}>
              {(target) => <IconButton icon="copy" size={24} iconSize={14} label={t("workspace.copyPath")} testID="details-path-copy"
                onPress={() => copyText(target())} />}
            </If>
          </SummaryLine>
        )}
      </If>
      <If when={detailsRowVisible("branch") ? branchOf(props.thread) : undefined}>
        {(name) => (
          <SummaryLine>
            <SummaryIcon><Icon name="branch" size={14} tone="3" /></SummaryIcon>
            <View class="min-w-0 flex-1"><Txt size="small" tone="2" lines={1} middle>{name()}</Txt></View>
            <If when={syncText(props.thread)}>{(text) => <Txt size="small" tone="3" tabular>{text()}</Txt>}</If>
            <If when={props.thread.gitStatus?.branch}>
              {(branch) => <IconButton icon="copy" size={24} iconSize={14} label={t("details.copyBranch")} testID="details-copy-branch"
                onPress={() => copyText(branch())} />}
            </If>
          </SummaryLine>
        )}
      </If>
    </SummaryBody>
  );
}
