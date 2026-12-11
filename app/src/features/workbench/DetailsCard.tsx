import { floating } from "../../ui/styles";
import { Scroll, View } from "nsh";
import { t } from "nsh/i18n";
import { formatClock, tn } from "../../i18n/format";
import { desktopText } from "../../i18n/locale";
import { environmentOf, isOnline, isScratch, LOCAL, projectOf, rootOf } from "../../store/session";
import { openStewardDialog, stewardOf } from "../../store/steward";
import { currentThread } from "../../store/selection";
import type { ThreadView } from "../../store/types";
import { canOpenEditor, editorChoicesFor, editorLabel, loadEditors, openInEditor, opensLocally, preferredEditorFor } from "./editors";
import { Icon } from "../../ui/Icon";
import { ContextMenu, Menu, MenuItem, MenuNote, MenuSeparator } from "../../ui/Menu";
import { Txt } from "../../ui/Txt";
import { DiffCounts } from "../../shared/DiffCounts";
import { activeRoute, connectionDetail, connectionState, networkNames } from "../../shared/connection";
import { openSettings } from "../../shared/dialogs";
import { retry } from "../environments/actions";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { copyText, reveal } from "../../shared/feedback";
import { environmentName, shortPath, shortRef, workspaceName } from "../../shared/names";
import { detailsRowVisible, resetDetailsRows, setDetailsRowVisible, type DetailsRow } from "../../shared/layout";
import { openWorkbench } from "../../shared/panes";
import { summaryOf } from "./git";
import { requestDiffScope } from "./diff";
import { Crew, SideChats } from "./AgentCrew";
import { AutomationsRow } from "./AutomationsRow";
import { ContextRow } from "./ContextRow";
import { GitActions } from "./GitActions";
import { PullRequestDetailsRow } from "./PullRequestPanel";
import { IssueDetailsRow } from "../thread/Issues";
import { DetailRow, Divider, MenuRow, SplitRow } from "./DetailsParts";
import { canMoveToWorktree, moveThreadToWorktree } from "../sidebar/worktree";
import { stewardStatusMeta } from "../steward/stewardPresentation";
import { prefs } from "../settings/prefs";
import { BranchPopover, canOpenBranchPicker } from "./BranchPicker";

function EnvironmentRow(props: { thread: ThreadView }) {
  const env = () => environmentOf(props.thread.envId);
  const local = () => props.thread.envId === LOCAL;
  const label = () => (local() ? desktopText("details.thisMac") : environmentName(env(), props.thread.envId));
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
      <EnvIndicator envId={props.thread.envId} size={16} />
      <Txt tone="1" lines={1} grow>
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
    <Menu label={t("envbar.runOn")} align="end" width="details" testID="details-location-menu" trigger={trigger}>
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
  const placeLabel = () => <Txt testID="details-checkout-place" size="small" tone="3" lines={1}>{place()}</Txt>;
  const trigger = (
    <MenuRow testID="details-checkout">
      <Icon name={isRepo() ? "branch" : "folder"} size={16} tone="3" hoverTone="1" />
      <If
        when={branch()}
        else={
          <Txt tone="1" lines={1} grow>
            {workspaceName(projectOf(props.thread))}
          </Txt>
        }
      >
        {(name) => (
          <Txt testID="details-branch" tone="1" lines={1} grow>
            {name()}
          </Txt>
        )}
      </If>
      <If when={isRepo()}>
        {placeLabel()}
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
          <If when={opensLocally(props.thread)}>
            <MenuItem icon="external" label={desktopText("settings.workspace.reveal")} testID="details-location-reveal" onSelect={() => reveal(path())} />
          </If>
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
          <Menu label={t("details.checkout.menu")} align="end" width="details" testID="details-checkout-menu" trigger={trigger}>
            {menuItems(path)}
          </Menu>
        }>
          <View testID="details-checkout">
            <SplitRow
              icon="branch"
              middle
              label={branch() ?? t("envbar.detached")}
              accessibilityLabel={t("branchPicker.switch")}
              detail={placeLabel()}
              disabled={!canOpenBranchPicker(props.thread)}
              menuLabel={t("details.checkout.menu")}
              menuTestID="details-checkout-menu"
              triggerTestID="details-checkout-options"
              renderControl={(body) => (
                <BranchPopover thread={props.thread} placement="bottom" trigger={
                  <View testID="details-branch-picker" accessibilityLabel={t("branchPicker.switch")}
                    class="min-w-0 flex-1 rounded-l-lg transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3 aria-expanded:bg-surface-2 focus-visible:ring-2 focus-visible:ring-focus ring-inset ring-offset-1"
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
  const totals = () => {
    const status = props.thread.gitStatus;
    const fallback = summary();
    if (!status) {
      return { baseRef: fallback?.baseRef, insertions: fallback?.againstBase.additions ?? 0, deletions: fallback?.againstBase.deletions ?? 0 };
    }
    const branch = status.branchChanges ? { baseRef: status.branchChanges.baseRef, ...status.branchChanges.lines } : undefined;
    const tree = status.workingTree ? { baseRef: undefined, ...status.workingTree } : undefined;
    const changed = (lines: { insertions: number; deletions: number } | undefined) => Boolean(lines && lines.insertions + lines.deletions > 0);
    const selected = [branch, tree].find(changed) ?? branch ?? tree;
    return { baseRef: selected?.baseRef, insertions: selected?.insertions ?? 0, deletions: selected?.deletions ?? 0 };
  };
  const base = () => {
    const ref = totals().baseRef;
    const name = ref ? shortRef(ref) : undefined;
    return name && name !== props.thread.gitStatus?.branch ? name : undefined;
  };
  const note = () => {
    const against = base();
    return against ? t("details.against", { base: against }) : t("details.uncommitted");
  };
  return (
    <If when={summary()?.repo || props.thread.gitStatus}>
      <DetailRow
        icon="diff"
        label={t("details.changes")}
        note={note()}
        tooltip={note()}
        testID="details-changes"
        detail={<DiffCounts added={totals().insertions} removed={totals().deletions} showZero />}
        onPress={() => {
          requestDiffScope(base() ? "base" : "uncommitted");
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
  automations: () => t("details.row.automations"),
  steward: () => t("steward.title"),
  context: () => t("details.row.context"),
};

const ROWS: DetailsRow[] = ["location", "editor", "branch", "pr", "issues", "git", "changes", "subagents", "automations", "steward", "context"];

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

function StewardDetailsRow(props: { thread: ThreadView }) {
  const project = () => projectOf(props.thread);
  const summary = () => stewardOf(props.thread.envId, props.thread.projectId);
  const detailText = () => {
    const current = summary();
    if (!current || !current.enabled) return t("steward.off");
    if (current.openProposalCount > 0) return tn("steward.openCount", current.openProposalCount);
    return stewardStatusMeta[current.status].label();
  };
  const detailTone = () => {
    const current = summary();
    if (!current || !current.enabled) return "3" as const;
    return stewardStatusMeta[current.status].tone;
  };
  const nextReportNote = () => {
    const current = summary();
    if (!current || !current.enabled || current.nextReportAt == null) return undefined;
    const mode = prefs().timeFormat === "12h" ? "12h" : "24h";
    return t("steward.details.nextReport", { time: formatClock(current.nextReportAt, mode) });
  };
  return (
    <If when={project() && !isScratch(project())}>
      <DetailRow
        icon="shield"
        label={t("steward.title")}
        note={nextReportNote()}
        testID="details-steward"
        detail={<Txt size="small" tone={detailTone()}>{detailText()}</Txt>}
        onPress={() => openStewardDialog(props.thread.envId, props.thread.projectId)}
      />
    </If>
  );
}

export function DetailsCard(props: { maxHeight: number }) {
  return (
    <If when={currentThread()}>
      {(thread) => (
        <ContextMenu
          trigger={
            <View testID="details-card" class={`w-[296px] overflow-hidden rounded-(--radius-dock) shadow-lg ${floating}`} style={{ maxHeight: Math.max(120, props.maxHeight) }}>
              <Scroll testID="details-scroll" class="min-h-0 shrink" contentClass="p-1.5">
                <If when={detailsRowVisible("location")}>
                  <EnvironmentRow thread={thread()} />
                </If>
                <If when={detailsRowVisible("editor") && canOpenEditor(thread())}>
                  <EditorRow thread={thread()} />
                </If>
                <If when={detailsRowVisible("branch") || detailsRowVisible("git") || detailsRowVisible("changes")}>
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
                <If when={detailsRowVisible("git")}>
                  <GitActions thread={thread()} />
                </If>
                <If when={detailsRowVisible("changes")}>
                  <ChangesRow thread={thread()} />
                </If>
                <If when={detailsRowVisible("subagents")}>
                  <Crew thread={thread()} />
                  <SideChats thread={thread()} />
                </If>
                <If when={detailsRowVisible("automations")}>
                  <AutomationsRow thread={thread()} />
                </If>
                <If when={detailsRowVisible("steward")}>
                  <StewardDetailsRow thread={thread()} />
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
