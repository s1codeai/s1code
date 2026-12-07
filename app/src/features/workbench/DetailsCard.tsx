import { Scroll, View } from "nsh";
import { t } from "nsh/i18n";
import { environmentOf, isOnline, LOCAL, projectOf, rootOf } from "../../store/session";
import { currentThread } from "../../store/selection";
import type { ThreadView } from "../../store/types";
import { canOpenEditor, editorChoicesFor, editorLabel, loadEditors, openInEditor, opensLocally, preferredEditorFor } from "./editors";
import { Icon } from "../../ui/Icon";
import { ContextMenu, Menu, MenuItem, MenuNote, MenuSeparator } from "../../ui/Menu";
import { Txt } from "../../ui/Txt";
import { DiffCounts } from "../thread/FileList";
import { activeRoute, connectionDetail, connectionState, networkNames } from "../../shared/connection";
import { openSettings } from "../../shared/dialogs";
import { retry } from "../environments/actions";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { copyText, reveal } from "../../shared/feedback";
import { environmentName, shortPath, workspaceName } from "../../shared/names";
import { detailsRowVisible, resetDetailsRows, setDetailsRowVisible, type DetailsRow } from "../../shared/layout";
import { openWorkbench } from "../../shared/panes";
import { summaryOf } from "./git";
import { requestDiffScope } from "./diff";
import { Crew, SideChats } from "./AgentCrew";
import { ContextRow } from "./ContextRow";
import { GitActions } from "./GitActions";
import { DetailRow, Divider, MenuRow, SplitRow } from "./DetailsParts";
import { canMoveToWorktree, moveThreadToWorktree } from "../sidebar/worktree";

function EnvironmentRow(props: { thread: ThreadView }) {
  const env = () => environmentOf(props.thread.envId);
  const local = () => props.thread.envId === LOCAL;
  const label = () => (local() ? t("details.thisMac") : environmentName(env(), props.thread.envId));
  const online = () => isOnline(props.thread.envId);
  const route = () => {
    const current = env();
    return current ? activeRoute(current) : undefined;
  };
  const status = () => {
    if (!online()) return connectionState(env());
    const current = route();
    return current ? networkNames[current.network]() : undefined;
  };
  const retryable = () => {
    const connection = env()?.connection;
    return !local() && connection !== undefined && connection !== "online" && connection !== "connecting";
  };
  const trigger = (
    <MenuRow testID="details-location">
      <EnvIndicator envId={props.thread.envId} />
      <Txt tone="2" hoverTone="1" lines={1} grow>
        {label()}
      </Txt>
      <If when={status()}>
        {(text) => (
          <Txt testID="connection-detail" size="small" tone={online() ? "3" : "warning"} lines={1}>
            {text()}
          </Txt>
        )}
      </If>
    </MenuRow>
  );
  return (
    <Menu label={t("envbar.runOn")} align="end" testID="details-location-menu" trigger={trigger}>
      <MenuNote text={t("details.runsOn", { name: label() })} />
      <If when={!online()}>
        <MenuNote text={connectionDetail(env())} />
      </If>
      <If when={route()}>
        {(current) => <MenuNote text={current().origin} />}
      </If>
      <If when={retryable() ? env() : undefined}>
        {(current) => <MenuItem icon="refresh" label={t("remote.retry")} testID="details-location-retry" onSelect={() => retry(current())} />}
      </If>
      <MenuItem icon="settings" label={t("details.environmentSettings")} testID="details-location-settings" onSelect={() => openSettings("environment")} />
    </Menu>
  );
}

function EditorRow(props: { thread: ThreadView }) {
  void loadEditors();
  const current = () => preferredEditorFor(props.thread);
  return (
    <If when={current()}>
      {(editor) => (
        <SplitRow
          icon="code"
          label={t("details.openIn", { editor: editorLabel(editor().kind) })}
          testID="details-editor"
          menuLabel={t("details.chooseEditor")}
          menuTestID="details-editor-menu"
          onPress={() => openInEditor(props.thread, editor().kind)}
        >
          <Each of={editorChoicesFor(props.thread)} key={(candidate) => candidate.kind}>
            {(candidate) => (
              <MenuItem
                label={editorLabel(candidate().kind)}
                checkable
                checked={candidate().kind === editor().kind}
                onSelect={() => openInEditor(props.thread, candidate().kind, undefined, true)}
              />
            )}
          </Each>
        </SplitRow>
      )}
    </If>
  );
}

function CheckoutRow(props: { thread: ThreadView }) {
  const root = () => rootOf(props.thread);
  const status = () => props.thread.gitStatus;
  const checkedOut = () => status() ? status()?.branch : props.thread.branch ?? summaryOf(props.thread)?.branch;
  const branch = () => checkedOut() ?? (status() ? t("envbar.detached") : undefined);
  const inWorktree = () => props.thread.worktreePath != null;
  const place = () => (inWorktree() ? t("details.checkout.worktree") : t("details.checkout.local"));
  const isRepo = () => branch() !== undefined;
  const trigger = (
    <MenuRow testID="details-checkout">
      <Icon name={isRepo() ? "branch" : "folder"} size={14} tone="3" hoverTone="1" />
      <If
        when={branch()}
        else={
          <Txt tone="2" hoverTone="1" lines={1} grow>
            {workspaceName(projectOf(props.thread))}
          </Txt>
        }
      >
        {(name) => (
          <Txt testID="details-branch" tone="2" hoverTone="1" lines={1} grow>
            {name()}
          </Txt>
        )}
      </If>
      <If when={isRepo()}>
        <Txt testID="details-checkout-place" size="small" tone="3" lines={1}>
          {place()}
        </Txt>
      </If>
    </MenuRow>
  );
  return (
    <If when={root()}>
      {(path) => (
        <Menu label={t("details.checkout.menu")} align="end" testID="details-checkout-menu" trigger={trigger}>
          <MenuNote text={shortPath(path())} />
          <If when={isRepo()}>
            <MenuItem
              testID="details-checkout-local"
              checkable
              checked={!inWorktree()}
              disabled={inWorktree()}
              label={t("details.checkout.local")}
            />
            <MenuItem
              testID="details-checkout-worktree"
              checkable
              checked={inWorktree()}
              disabled={!inWorktree() && !canMoveToWorktree(props.thread)}
              label={inWorktree() ? t("details.checkout.worktree") : t("worktree.move")}
              onSelect={() => { if (!inWorktree()) void moveThreadToWorktree(props.thread); }}
            />
            <MenuSeparator />
          </If>
          <If when={opensLocally(props.thread)}>
            <MenuItem icon="external" label={t("settings.workspace.reveal")} testID="details-location-reveal" onSelect={() => reveal(path())} />
          </If>
          <MenuItem icon="copy" label={t("workspace.copyPath")} testID="details-location-copy" onSelect={() => copyText(path())} />
          <If when={checkedOut()}>
            {(name) => <MenuItem icon="branch" label={t("details.copyBranch")} testID="details-copy-branch" onSelect={() => copyText(name())} />}
          </If>
        </Menu>
      )}
    </If>
  );
}

function ChangesRow(props: { thread: ThreadView }) {
  const summary = () => summaryOf(props.thread);
  return (
    <If when={summary()?.repo ? summary() : null}>
      {(value) => (
        <DetailRow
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

const rowLabels: Record<DetailsRow, () => string> = {
  location: () => t("details.row.location"),
  editor: () => t("details.row.editor"),
  branch: () => t("details.row.branch"),
  changes: () => t("details.row.changes"),
  git: () => t("git.action.label"),
  subagents: () => t("details.row.subagents"),
  context: () => t("details.row.context"),
};

const ROWS: DetailsRow[] = ["location", "editor", "branch", "changes", "git", "subagents", "context"];

function RowsMenu() {
  return (
    <>
      <Each of={ROWS}>
        {(row) => (
          <MenuItem
            label={rowLabels[row()]()}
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

export function DetailsCard(props: { maxHeight: number }) {
  return (
    <If when={currentThread()}>
      {(thread) => (
        <ContextMenu
          trigger={
            <View testID="details-card" class="w-[296px] overflow-hidden rounded-(--radius-dock) border border-line-1 bg-raised shadow-lg" style={{ maxHeight: Math.max(120, props.maxHeight) }}>
              <Scroll testID="details-scroll" class="min-h-0 shrink" contentClass="p-1.5">
                <If when={detailsRowVisible("location")}>
                  <EnvironmentRow thread={thread()} />
                </If>
                <If when={detailsRowVisible("editor") && canOpenEditor(thread())}>
                  <EditorRow thread={thread()} />
                </If>
                <If when={detailsRowVisible("branch") || detailsRowVisible("changes")}>
                  <Divider />
                </If>
                <If when={detailsRowVisible("branch")}>
                  <CheckoutRow thread={thread()} />
                </If>
                <If when={detailsRowVisible("changes")}>
                  <ChangesRow thread={thread()} />
                </If>
                <If when={detailsRowVisible("git")}>
                  <GitActions thread={thread()} />
                </If>
                <If when={detailsRowVisible("subagents")}>
                  <Crew thread={thread()} />
                  <SideChats thread={thread()} />
                </If>
                <If when={detailsRowVisible("context")}>
                  <ContextRow thread={thread()} />
                </If>
              </Scroll>
            </View>
          }
        >
          <RowsMenu />
        </ContextMenu>
      )}
    </If>
  );
}
