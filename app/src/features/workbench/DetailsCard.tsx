import { locale, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { allThreads, approvals, currentThread, environmentOf, projectOf, type ThreadView } from "../../store/client";
import { editorChoices, editorLabel, loadEditors, openInEditor, preferredEditor } from "./editors";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { ContextMenu, Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { contextUsage } from "../composer/ContextRing";
import { DiffCounts } from "../thread/FileList";
import { copyText } from "../shell/feedback";
import {
  detailsRowVisible,
  openSideChat,
  openWorkbench,
  resetDetailsRows,
  setDetailsRowVisible,
  type DetailsRow,
} from "../shell/state";
import { isSideChat } from "./actions";
import { summaryOf } from "./git";
import { requestDiffScope } from "./DiffPanel";

function Row(props: {
  icon: IconName;
  label: string;
  detail?: JSX.Element;
  testID?: string;
  tooltip?: string;
  onPress?: () => void;
}) {
  const body = (
    <View class="h-8 w-full flex-row items-center gap-2.5 px-2.5">
      <Icon name={props.icon} size={14} tone="3" hoverTone="1" />
      <Txt tone="2" hoverTone="1" lines={1} grow>
        {props.label}
      </Txt>
      {props.detail}
    </View>
  );
  return (
    <If when={props.onPress} else={<View testID={props.testID}>{body}</View>}>
      {(press) => (
        <Pressable
          shape="row"
          label={props.label}
          testID={props.testID}
          tooltip={props.tooltip ? <Tip label={props.tooltip} placement="bottom" /> : undefined}
          onPress={press()}
        >
          {body}
        </Pressable>
      )}
    </If>
  );
}

function LocationRow(props: { thread: ThreadView }) {
  const root = () => projectOf(props.thread)?.workspaceRoot ?? "";
  const label = () => (environmentOf(props.thread.envId)?.kind === "local" ? t("details.thisMac") : props.thread.envId);
  return (
    <ContextMenu trigger={<Row icon="laptop" label={label()} tooltip={root()} testID="details-location" />}>
      <MenuItem label={t("files.copyPath")} disabled={!root()} onSelect={() => copyText(root())} />
    </ContextMenu>
  );
}

function EditorRow(props: { thread: ThreadView }) {
  loadEditors();
  const current = () => preferredEditor();
  return (
    <If when={current()}>
      {(editor) => (
        <View class="w-full flex-row items-center">
          <View class="min-w-0 flex-1">
            <Row
              icon="code"
              label={t("details.openIn", { editor: editorLabel(editor().kind) })}
              testID="details-editor"
              onPress={() => openInEditor(props.thread, editor().kind)}
            />
          </View>
          <Menu label={t("details.chooseEditor")} align="end" width="narrow" testID="details-editor-menu" trigger={<MenuIconTrigger icon="chevron-down" size={28} iconSize={14} />}>
            <Each of={editorChoices()} key={(candidate) => candidate.kind}>
              {(candidate) => (
                <MenuItem
                  label={editorLabel(candidate().kind)}
                  checkable
                  checked={candidate().kind === editor().kind}
                  onSelect={() => openInEditor(props.thread, candidate().kind, undefined, true)}
                />
              )}
            </Each>
          </Menu>
        </View>
      )}
    </If>
  );
}

function BranchRow(props: { thread: ThreadView }) {
  const summary = () => summaryOf(props.thread);
  return (
    <If when={summary()?.branch}>
      {(branch) => (
        <ContextMenu trigger={<Row icon="branch" label={branch()} testID="details-branch" tooltip={branch()} />}>
          <MenuItem label={t("details.copyBranch")} onSelect={() => copyText(branch())} />
        </ContextMenu>
      )}
    </If>
  );
}

function ChangesRow(props: { thread: ThreadView }) {
  const summary = () => summaryOf(props.thread);
  return (
    <If when={summary()?.repo ? summary() : null}>
      {(value) => (
        <Row
          icon="diff"
          label={t("details.changes")}
          testID="details-changes"
          detail={
            <View class="shrink-0 flex-row items-center gap-2">
              <If when={value().baseRef}>
                {(base) => (
                  <Txt size="small" tone="4" lines={1}>
                    {t("details.against", { base: base() })}
                  </Txt>
                )}
              </If>
              <If when={value().againstBase.additions + value().againstBase.deletions > 0}>
                <DiffCounts added={value().againstBase.additions} removed={value().againstBase.deletions} />
              </If>
            </View>
          }
          onPress={() => {
            requestDiffScope("base");
            openWorkbench("changes");
          }}
        />
      )}
    </If>
  );
}

function SessionsRow(props: { thread: ThreadView }) {
  const children = () =>
    allThreads().filter((candidate) => candidate.parentThreadId === props.thread.threadId && candidate.envId === props.thread.envId && !candidate.archived);
  const parent = () =>
    props.thread.parentThreadId ? allThreads().find((candidate) => candidate.threadId === props.thread.parentThreadId && candidate.envId === props.thread.envId) : undefined;
  const waiting = (child: ThreadView) => approvals().some((approval) => approval.threadId === child.threadId && approval.envId === child.envId);
  return (
    <If when={children().length > 0 || parent()}>
      <View class="mx-1 my-1 h-px bg-line-1" />
      <View class="px-2.5 pb-0.5 pt-1">
        <Txt size="small" tone="4">
          {t("details.sessions")}
        </Txt>
      </View>
      <Each of={children().slice(0, 6)} key={(child) => child.threadId}>
        {(child) => (
          <Row
            icon={isSideChat(child()) ? "chat" : "cube"}
            label={child().title || (isSideChat(child()) ? t("sideChat.untitled") : t("chip.subagent"))}
            testID={`details-session-${child().threadId}`}
            tooltip={isSideChat(child()) ? t("details.openSideChat") : t("details.openSubagent")}
            detail={
              <If when={waiting(child()) || child().busy}>
                <View class="size-1.5 shrink-0 rounded-full" classList={{ "bg-focus": waiting(child()), "bg-fg-3": !waiting(child()) }} />
              </If>
            }
            onPress={() => openSideChat(child().threadId, child().envId)}
          />
        )}
      </Each>
      <If when={children().length > 6}>
        <View class="px-2.5 py-1">
          <Txt size="small" tone="4">
            {tn("details.moreSessions", children().length - 6)}
          </Txt>
        </View>
      </If>
    </If>
  );
}

function percentText(share: number): string {
  return new Intl.NumberFormat(locale(), { style: "percent", maximumFractionDigits: 0 }).format(share);
}

function ContextRow() {
  const usage = () => contextUsage();
  return (
    <If when={usage()?.max ? usage() : null}>
      {(value) => {
        const share = () => Math.min(1, value().used / (value().max ?? 1));
        return (
          <View class="h-8 w-full flex-row items-center gap-2.5 px-2.5" testID="details-context">
            <Txt tone="2">{t("details.context")}</Txt>
            <View class="h-1 flex-1 overflow-hidden rounded-full bg-surface-3">
              <View class="h-full rounded-full" classList={{ "bg-fg-3": share() < 0.8, "bg-warning": share() >= 0.8 }} style={{ width: `${Math.round(share() * 100)}%` }} />
            </View>
            <Txt size="small" tone="3" tabular>{percentText(share())}</Txt>
          </View>
        );
      }}
    </If>
  );
}

function rowLabel(row: DetailsRow): string {
  switch (row) {
    case "location":
      return t("details.row.location");
    case "editor":
      return t("details.row.editor");
    case "branch":
      return t("details.row.branch");
    case "changes":
      return t("details.row.changes");
    case "sessions":
      return t("details.row.sessions");
    default:
      return t("details.row.context");
  }
}

const ROWS: DetailsRow[] = ["location", "editor", "branch", "changes", "sessions", "context"];

function RowsMenu() {
  return (
    <>
      <Each of={ROWS}>
        {(row) => (
          <MenuItem
            label={rowLabel(row())}
            checkable
            checked={detailsRowVisible(row())}
            closeOnSelect={false}
            onSelect={() => setDetailsRowVisible(row(), !detailsRowVisible(row()))}
          />
        )}
      </Each>
      <MenuSeparator />
      <MenuItem label={t("details.resetRows")} onSelect={resetDetailsRows} />
    </>
  );
}

export function DetailsCard() {
  return (
    <If when={currentThread()}>
      {(thread) => (
        <ContextMenu
          trigger={
            <View testID="details-card" class="w-[272px] rounded-(--radius-dock) border border-line-1 bg-raised p-1.5 shadow-lg">
              <If when={detailsRowVisible("location")}>
                <LocationRow thread={thread()} />
              </If>
              <If when={detailsRowVisible("editor")}>
                <EditorRow thread={thread()} />
              </If>
              <If when={detailsRowVisible("branch") || detailsRowVisible("changes")}>
                <View class="mx-1 my-1 h-px bg-line-1" />
              </If>
              <If when={detailsRowVisible("branch")}>
                <BranchRow thread={thread()} />
              </If>
              <If when={detailsRowVisible("changes")}>
                <ChangesRow thread={thread()} />
              </If>
              <If when={detailsRowVisible("sessions")}>
                <SessionsRow thread={thread()} />
              </If>
              <If when={detailsRowVisible("context")}>
                <ContextRow />
              </If>
            </View>
          }
        >
          <RowsMenu />
        </ContextMenu>
      )}
    </If>
  );
}
