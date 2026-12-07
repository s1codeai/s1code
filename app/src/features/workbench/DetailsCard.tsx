import { Scroll, View } from "nsh";
import { t } from "nsh/i18n";
import { environmentOf, isOnline, projectOf, rootOf } from "../../store/session";
import { currentThread } from "../../store/selection";
import type { ThreadView } from "../../store/types";
import { editorChoices, editorLabel, loadEditors, openInEditor, preferredEditor } from "./editors";
import { Icon } from "../../ui/Icon";
import { ContextMenu, Menu, MenuItem, MenuNote, MenuSeparator } from "../../ui/Menu";
import { Txt } from "../../ui/Txt";
import { DiffCounts } from "../thread/FileList";
import { connectionDetail } from "../../shared/connection";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { copyText, reveal } from "../../shared/feedback";
import { shortPath, shortRef, workspaceName } from "../../shared/names";
import { detailsRowVisible, resetDetailsRows, setDetailsRowVisible, type DetailsRow } from "../../shared/layout";
import { openWorkbench } from "../../shared/panes";
import { summaryOf } from "./git";
import { requestDiffScope } from "./diff";
import { Crew, SideChats } from "./AgentCrew";
import { ContextRow } from "./ContextRow";
import { GitActions } from "./GitActions";
import { PullRequestDetailsRow } from "./PullRequestPanel";
import { IssueDetailsRow } from "../thread/Issues";
import { DetailRow, Divider, MenuRow, SplitRow } from "./DetailsParts";
import { canMoveToWorktree, moveThreadToWorktree } from "../sidebar/worktree";
import { BranchPopover, canOpenBranchPicker } from "./BranchPicker";

function EnvironmentRow(props: { thread: ThreadView }) {
  const env = () => environmentOf(props.thread.envId);
  const label = () => (env()?.kind === "local" ? t("details.thisMac") : props.thread.envId);
  const online = () => isOnline(props.thread.envId);
  const trigger = (
    <MenuRow testID="details-location">
      <EnvIndicator envId={props.thread.envId} />
      <Txt tone="2" hoverTone="1" lines={1} grow>
        {label()}
      </Txt>
      <If when={!online()}>
        <Txt testID="connection-detail" size="small" tone="warning" lines={1}>
          {connectionDetail(env())}
        </Txt>
      </If>
    </MenuRow>
  );
  return (
    <Menu label={t("envbar.runOn")} align="end" testID="details-location-menu" trigger={trigger}>
      <MenuNote text={t("envbar.runOn")} />
      <MenuItem
        checkable
        checked
        leading={<EnvIndicator envId={props.thread.envId} />}
        label={label()}
        description={online() ? undefined : connectionDetail(env())}
      />
    </Menu>
  );
}

function EditorRow(props: { thread: ThreadView }) {
  void loadEditors();
  const current = () => preferredEditor();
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
  const placeLabel = <Txt testID="details-checkout-place" size="small" tone="3" lines={1}>{place()}</Txt>;
  const trigger = (
    <MenuRow testID="details-checkout">
      <Icon name={isRepo() ? "branch" : "folder"} size={16} tone="3" hoverTone="1" />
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
        {placeLabel}
      </If>
    </MenuRow>
  );
  const menuItems = (path: () => string) => (
    <>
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
          <MenuItem icon="external" label={t("settings.workspace.reveal")} testID="details-location-reveal" onSelect={() => reveal(path())} />
          <MenuItem icon="copy" label={t("workspace.copyPath")} testID="details-location-copy" onSelect={() => copyText(path())} />
          <If when={summaryOf(props.thread)?.repo || props.thread.gitStatus}>
            <MenuItem icon="commit" label={t("workbench.history")} testID="details-open-history" onSelect={() => openWorkbench("history")} />
          </If>
          <If when={checkedOut()}>
            {(name) => <MenuItem icon="branch" label={t("details.copyBranch")} testID="details-copy-branch" onSelect={() => copyText(name())} />}
          </If>
    </>
  );
  return (
    <If when={root()}>
      {(path) => (
        <If when={props.thread.branchPickerAvailable} else={
          <Menu label={t("details.checkout.menu")} align="end" testID="details-checkout-menu" trigger={trigger}>
            {menuItems(path)}
          </Menu>
        }>
          <View testID="details-checkout">
            <SplitRow
              icon="branch"
              middle
              label={branch() ?? t("envbar.detached")}
              accessibilityLabel={t("branchPicker.switch")}
              detail={placeLabel}
              disabled={!canOpenBranchPicker(props.thread)}
              menuLabel={t("details.checkout.menu")}
              menuTestID="details-checkout-menu"
              triggerTestID="details-checkout-options"
              renderControl={(body) => (
                <BranchPopover thread={props.thread} placement="bottom" trigger={
                  <View testID="details-branch-picker" accessibilityLabel={t("branchPicker.switch")}
                    class="min-w-0 flex-1 rounded-l-lg hover:bg-surface-2 active:bg-surface-3 aria-expanded:bg-surface-2 focus-visible:ring-2 focus-visible:ring-focus ring-inset ring-offset-1"
                    classList={{ "opacity-65": !canOpenBranchPicker(props.thread) }}>
                    {body}
                  </View>
                } />
              )}
            >
              {menuItems(path)}
            </SplitRow>
          </View>
        </If>
      )}
    </If>
  );
}

function ChangesRow(props: { thread: ThreadView }) {
  const summary = () => summaryOf(props.thread);
  const changes = () => props.thread.gitStatus?.branchChanges;
  const baseRef = () => changes()?.baseRef ?? summary()?.baseRef;
  const inserted = () => changes()?.lines.insertions ?? summary()?.againstBase.additions ?? 0;
  const deleted = () => changes()?.lines.deletions ?? summary()?.againstBase.deletions ?? 0;
  return (
    <If when={summary()?.repo || props.thread.gitStatus}>
      <DetailRow
        icon="diff"
        label={t("details.changes")}
        testID="details-changes"
        detail={
          <View class="shrink-0 flex-row items-center gap-2">
            <If when={baseRef()}>
              {(base) => (
                <Txt size="small" tone="4" lines={1}>
                  {t("details.against", { base: shortRef(base()) })}
                </Txt>
              )}
            </If>
            <If when={inserted() + deleted() > 0}>
              <DiffCounts added={inserted()} removed={deleted()} />
            </If>
          </View>
        }
        onPress={() => {
          requestDiffScope(baseRef() ? "base" : "uncommitted");
          openWorkbench("changes");
        }}
      />
    </If>
  );
}

const rowLabels: Record<DetailsRow, () => string> = {
  location: () => t("details.row.location"),
  editor: () => t("details.row.editor"),
  branch: () => t("details.row.branch"),
  pr: () => t("workbench.pr"),
  issues: () => t("issue.issues"),
  changes: () => t("details.row.changes"),
  git: () => t("git.action.label"),
  subagents: () => t("details.row.subagents"),
  context: () => t("details.row.context"),
};

const ROWS: DetailsRow[] = ["location", "editor", "branch", "pr", "issues", "changes", "git", "subagents", "context"];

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
                <If when={detailsRowVisible("editor")}>
                  <EditorRow thread={thread()} />
                </If>
                <If when={detailsRowVisible("branch") || detailsRowVisible("changes")}>
                  <Divider />
                </If>
                <If when={detailsRowVisible("branch")}>
                  <CheckoutRow thread={thread()} />
                </If>
                <If when={detailsRowVisible("pr") ? thread().pullRequests[0] : null}>
                  {(pr) => <PullRequestDetailsRow thread={thread()} pr={pr()} />}
                </If>
                <If when={detailsRowVisible("issues")}>
                  <Each of={thread().issues} key={(link) => link.url}>
                    {(link) => <IssueDetailsRow thread={thread()} issue={link()} />}
                  </Each>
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
