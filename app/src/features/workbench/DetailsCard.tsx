import { locale, Scroll, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { agentSettings, saveAgentSettings } from "../../store/settings";
import { allThreads, approvals, environmentOf, projectOf, rootOf } from "../../store/session";
import { currentThread } from "../../store/selection";
import type { ThreadView, ContextKind, ContextReportView, ContextSliceView } from "../../store/types";
import { editorChoices, editorLabel, loadEditors, openInEditor, preferredEditor } from "./editors";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Button } from "../../ui/Button";
import { ContextMenu, Menu, MenuItem, MenuNote, MenuSeparator } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { Switch } from "../../ui/Switch";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { DiffCounts } from "../thread/FileList";
import { connectionDetail } from "../../shared/connection";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { copyText, persist, report, reveal } from "../../shared/feedback";
import { shortPath, workspaceName } from "../../shared/names";
import {
  contextExpanded,
  detailsRowVisible,
  resetDetailsRows,
  setDetailsRowVisible,
  toggleContextExpanded,
  type DetailsRow,
} from "../../shared/layout";
import { openSideChat, openWorkbench } from "../../shared/panes";
import { MeterBar, StackedBar, Swatch } from "../../ui/ContextBar";
import { contextOf, orderedSlices, sectionOf, toneOf, type ContextSection } from "./context";
import { isSideChat } from "./actions";
import { summaryOf } from "./git";
import { requestDiffScope } from "./DiffPanel";
import { Crew } from "./AgentCrew";
import { GitActions } from "./GitActions";
import { RowChevron, SplitRow } from "./SplitRow";
import { canMoveToWorktree, moveThreadToWorktree } from "../sidebar/worktree";
import { agentOf, compactReady, compactSupported, compactThread } from "./compact";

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

function EnvironmentRow(props: { thread: ThreadView }) {
  const env = () => environmentOf(props.thread.envId);
  const label = () => (env()?.kind === "local" ? t("details.thisMac") : props.thread.envId);
  const online = () => env()?.connection === "online";
  const trigger = (
    <View testID="details-location" class="group h-8 w-full flex-row items-center gap-2.5 rounded-md pl-2.5 transition-colors duration-100 hover:bg-surface-2 aria-expanded:bg-surface-2">
      <EnvIndicator envId={props.thread.envId} />
      <Txt tone="2" hoverTone="1" lines={1} grow>
        {label()}
      </Txt>
      <If when={!online()}>
        <Txt testID="connection-detail" size="small" tone="warning" lines={1}>
          {connectionDetail(env())}
        </Txt>
      </If>
      <RowChevron />
    </View>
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
  loadEditors();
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
  const trigger = (
    <View testID="details-checkout" class="group h-8 w-full flex-row items-center gap-2.5 rounded-md pl-2.5 transition-colors duration-100 hover:bg-surface-2 aria-expanded:bg-surface-2">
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
      <RowChevron />
    </View>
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
          <MenuItem icon="external" label={t("settings.workspace.reveal")} testID="details-location-reveal" onSelect={() => reveal(path())} />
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

function SideChats(props: { thread: ThreadView }) {
  const chats = () =>
    allThreads().filter((candidate) => candidate.parentThreadId === props.thread.threadId && candidate.envId === props.thread.envId && !candidate.archived && isSideChat(candidate));
  const waiting = (child: ThreadView) => approvals().some((approval) => approval.threadId === child.threadId && approval.envId === child.envId);
  return (
    <If when={chats().length > 0}>
      <View class="mx-1 my-1 h-px bg-line-1" />
      <View class="px-2.5 pb-0.5 pt-1" testID="details-side-chats">
        <Txt size="small" tone="4">
          {t("details.sideChats")}
        </Txt>
      </View>
      <Each of={chats().slice(0, 6)} key={(child) => child.threadId}>
        {(child) => (
          <Row
            icon="chat"
            label={child().title || t("sideChat.untitled")}
            testID={`details-session-${child().threadId}`}
            tooltip={t("details.openSideChat")}
            detail={
              <If when={waiting(child()) || child().busy}>
                <View class="size-1.5 shrink-0 rounded-full" classList={{ "bg-focus": waiting(child()), "bg-fg-3": !waiting(child()) }} />
              </If>
            }
            onPress={() => openSideChat(child().threadId, child().envId)}
          />
        )}
      </Each>
      <If when={chats().length > 6}>
        <View class="px-2.5 py-1">
          <Txt size="small" tone="4">
            {tn("details.moreSessions", chats().length - 6)}
          </Txt>
        </View>
      </If>
    </If>
  );
}

function SubagentsRow(props: { thread: ThreadView }) {
  return (
    <>
      <Crew thread={props.thread} />
      <SideChats thread={props.thread} />
    </>
  );
}

function percentText(share: number, digits = 0): string {
  return new Intl.NumberFormat(locale(), { style: "percent", minimumFractionDigits: digits, maximumFractionDigits: digits }).format(share);
}

function tokensText(value: number): string {
  return new Intl.NumberFormat(locale(), { notation: "compact", maximumFractionDigits: 1 }).format(value);
}

function sliceLabel(kind: ContextKind): string {
  switch (kind) {
    case "messages":
      return t("context.kind.messages");
    case "systemPrompt":
      return t("context.kind.systemPrompt");
    case "systemTools":
      return t("context.kind.systemTools");
    case "mcpTools":
      return t("context.kind.mcpTools");
    case "mcpInstructions":
      return t("context.kind.mcpInstructions");
    case "customAgents":
      return t("context.kind.customAgents");
    case "memoryFiles":
      return t("context.kind.memoryFiles");
    case "skills":
      return t("context.kind.skills");
    case "cachedInput":
      return t("context.kind.cachedInput");
    case "newInput":
      return t("context.kind.newInput");
    case "output":
      return t("context.kind.output");
    case "reasoning":
      return t("context.kind.reasoning");
    case "autocompactBuffer":
      return t("context.kind.autocompactBuffer");
    case "freeSpace":
      return t("context.kind.freeSpace");
    case "mcpToolsDeferred":
      return t("context.kind.mcpToolsDeferred");
    case "systemToolsDeferred":
      return t("context.kind.systemToolsDeferred");
    default:
      return t("context.kind.other");
  }
}

function SliceRow(props: { slice: ContextSliceView; window: number }) {
  const deferred = () => sectionOf(props.slice.kind) === "deferred";
  return (
    <View class="h-7 w-full flex-row items-center gap-2.5 px-2.5" testID={`context-slice-${props.slice.kind}`}>
      <Swatch tone={toneOf(props.slice.kind)} />
      <Txt tone="2" lines={1} grow>
        {sliceLabel(props.slice.kind)}
      </Txt>
      <Txt size="small" tone="3" tabular>
        {tokensText(props.slice.tokens)}
      </Txt>
      <View class="w-12 shrink-0 items-end">
        <If when={!deferred()} else={<Txt size="small" tone="4">{t("context.notCounted")}</Txt>}>
          <Txt size="small" tone="2" tabular>
            {percentText(props.slice.tokens / props.window, 1)}
          </Txt>
        </If>
      </View>
    </View>
  );
}

function DetailList(props: { label: string; count: number; testID: string; items: { key: string; label: string; tokens: number }[] }) {
  const open = signal(false);
  return (
    <If when={props.count > 0}>
      <Pressable shape="row" label={props.label} testID={props.testID} expanded={open()} onPress={() => open.update((value) => !value)}>
        <View class="h-7 w-full flex-row items-center gap-2.5 px-2.5">
          <Icon name={open() ? "chevron-down" : "chevron-right"} size={12} tone="4" />
          <Txt tone="2" hoverTone="1" lines={1} grow>
            {props.label}
          </Txt>
          <Txt size="small" tone="3" tabular>
            {props.count}
          </Txt>
        </View>
      </Pressable>
      <If when={open()}>
        <Each of={props.items} key={(item) => item.key}>
          {(item) => (
            <View class="h-6 w-full flex-row items-center gap-2 pl-8 pr-2.5" tooltip={<Tip label={item().label} placement="left" />}>
              <Txt size="small" tone="3" lines={1} grow>
                {item().label}
              </Txt>
              <Txt size="small" tone="4" tabular>
                {tokensText(item().tokens)}
              </Txt>
            </View>
          )}
        </Each>
      </If>
    </If>
  );
}

function ContextBreakdown(props: { report: ContextReportView }) {
  const slices = () => orderedSlices(props.report.slices);
  const section = (name: ContextSection) => slices().filter((slice) => sectionOf(slice.kind) === name);
  const segments = () =>
    [...section("used"), ...section("reserve").filter((slice) => slice.kind !== "freeSpace")].map((slice) => ({
      key: slice.kind,
      tone: toneOf(slice.kind),
      share: slice.tokens / props.report.window,
    }));
  return (
    <View class="w-full pb-1" testID="context-breakdown">
      <View class="w-full flex-row items-center gap-2 px-2.5 pb-2 pt-0.5">
        <Txt tone="1" grow>
          {t("context.usedShort", { used: Math.round((props.report.used / props.report.window) * 100) })}
        </Txt>
        <Txt size="small" tone="3" tabular>
          {t("context.ratio", { used: tokensText(props.report.used), max: tokensText(props.report.window) })}
        </Txt>
      </View>
      <View class="w-full px-2.5 pb-2">
        <StackedBar segments={segments()} testID="context-bar" />
      </View>
      <Each of={section("used")} key={(slice) => slice.kind}>
        {(slice) => <SliceRow slice={slice()} window={props.report.window} />}
      </Each>
      <If when={section("reserve").length > 0}>
        <View class="h-2" />
        <Each of={section("reserve")} key={(slice) => slice.kind}>
          {(slice) => <SliceRow slice={slice()} window={props.report.window} />}
        </Each>
      </If>
      <If when={section("deferred").length > 0}>
        <View class="h-2" />
        <Each of={section("deferred")} key={(slice) => slice.kind}>
          {(slice) => <SliceRow slice={slice()} window={props.report.window} />}
        </Each>
      </If>
      <DetailList
        label={t("context.kind.mcpTools")}
        count={props.report.mcpTools.length}
        testID="context-mcp-tools"
        items={props.report.mcpTools.map((tool) => ({ key: tool.name, label: tool.name, tokens: tool.tokens }))}
      />
      <DetailList
        label={t("context.kind.memoryFiles")}
        count={props.report.memoryFiles.length}
        testID="context-memory-files"
        items={props.report.memoryFiles.map((file) => ({ key: file.path, label: file.path, tokens: file.tokens }))}
      />
    </View>
  );
}

function CompactControls(props: { thread: ThreadView }) {
  const sending = signal(false);
  const agent = () => agentOf(props.thread);
  const name = () => agent()?.name ?? props.thread.agentId;
  const auto = () => agentSettings(props.thread.agentId).autoCompact;
  const press = async () => {
    if (sending()) return;
    sending.set(true);
    try {
      const result = await compactThread(props.thread);
      if (!result.ok) report(result);
    } finally {
      sending.set(false);
    }
  };
  return (
    <View class="w-full pb-1" testID="context-compact">
      <If when={compactSupported(props.thread)}>
        <View class="min-h-9 w-full flex-row items-center gap-2.5 px-2.5 py-1">
          <View class="min-w-0 flex-1">
            <Txt tone="2" lines={1}>
              {t("context.compact")}
            </Txt>
            <Txt size="small" tone="4">
              {props.thread.busy ? t("context.compactBusy") : t("context.compactHint")}
            </Txt>
          </View>
          <Button
            testID="context-compact-now"
            label={t("context.compactNow")}
            variant="outline"
            busy={sending()}
            disabled={sending() || !compactReady(props.thread)}
            onPress={() => void press()}
          />
        </View>
      </If>
      <View class="min-h-9 w-full flex-row items-center gap-2.5 px-2.5 py-1">
        <View class="min-w-0 flex-1">
          <Txt tone="2" lines={1}>
            {t("context.autoCompact")}
          </Txt>
          <Txt size="small" tone="4">
            {agent()?.capabilities.autoCompact ? t("context.autoCompactHint", { agent: name() }) : t("context.autoCompactManaged", { agent: name() })}
          </Txt>
        </View>
        <If when={agent()?.capabilities.autoCompact}>
          <Switch
            testID="context-auto-compact"
            label={t("context.autoCompact")}
            checked={auto()}
            onChange={(checked) => persist(saveAgentSettings(props.thread.agentId, { autoCompact: checked }))}
          />
        </If>
      </View>
    </View>
  );
}

function ContextRow(props: { thread: ThreadView }) {
  const gauge = () => contextOf(props.thread);
  return (
    <If when={gauge()}>
      {(value) => {
        const share = () => Math.min(1, value().used / value().window);
        const report = () => value().report;
        const canExpand = () => (report()?.slices.length ?? 0) > 0 || agentOf(props.thread) !== undefined;
        const open = () => canExpand() && contextExpanded();
        return (
          <View class="w-full" testID="details-context">
            <View class="mx-1 my-1 h-px bg-line-1" />
            <Pressable shape="row" label={t("details.context")} testID="details-context-toggle" expanded={open()} disabled={!canExpand()} onPress={toggleContextExpanded}>
              <View class="h-8 w-full flex-row items-center gap-1.5 px-2.5">
                <View class="mr-1 shrink-0">
                  <Icon name="usage" size={14} tone="3" hoverTone="1" />
                </View>
                <Txt tone="2" hoverTone="1">
                  {t("details.context")}
                </Txt>
                <If when={canExpand()}>
                  <Icon name={open() ? "chevron-down" : "chevron-right"} size={12} tone="4" />
                </If>
                <View class="flex-1" />
                <If when={!open()}>
                  <Txt size="small" tone="3" tabular>
                    {percentText(share())}
                  </Txt>
                  <MeterBar share={share()} />
                </If>
              </View>
            </Pressable>
            <If when={open()}>
              <CompactControls thread={props.thread} />
              <If when={report()?.slices.length ? report() : null}>
                {(full) => (
                  <>
                    <View class="mx-2.5 mb-2 h-px bg-line-1" />
                    <ContextBreakdown report={full()} />
                  </>
                )}
              </If>
            </If>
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
    case "git":
      return t("git.action.label");
    case "subagents":
      return t("details.row.subagents");
    default:
      return t("details.row.context");
  }
}

const ROWS: DetailsRow[] = ["location", "editor", "branch", "changes", "git", "subagents", "context"];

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
                  <View class="mx-1 my-1 h-px bg-line-1" />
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
                  <SubagentsRow thread={thread()} />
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
