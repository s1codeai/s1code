import { openUrl, keymap, Scroll, signal, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { launchOf } from "../../store/launches";
import { threadModel } from "../../store/models";
import { absolutePath, isOnline, LOCAL, projectOf, threadKey } from "../../store/session";
import { loadForgePullRequest } from "../../store/forge";
import type { ThreadView } from "../../store/types";
import { currentThread, openThread } from "../../store/selection";
import { Button } from "../../ui/Button";
import { ControlRow } from "../../ui/ControlRow";
import { Icon } from "../../ui/Icon";
import { FloatingIconButton, IconButton } from "../../ui/IconButton";
import { Kbd } from "../../ui/Kbd";
import { chatColumn } from "../../ui/appearance";
import { composerGutter, isNarrow, readingPane } from "../../ui/layout";
import { ContextMenu, Menu, MenuIconTrigger, MenuItem, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { PanelTab } from "../../ui/PanelTab";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { SortableTabs } from "../../ui/SortableTabs";
import { pillBarHeight, TitleBar } from "../../ui/TitleBar";
import { Txt } from "../../ui/Txt";
import { Composer } from "../composer/Composer";
import { copyText } from "../../shared/feedback";
import {
  activeWorkbenchPane,
  canReopenPane,
  closeWorkbenchPane,
  forgetPane,
  hideWorkbench,
  openSideChat,
  openWorkbench,
  orderPanes,
  pinPane,
  paneViewKey,
  reopenClosedPane,
  selectWorkbenchPane,
  toggleWorkbenchMaximized,
  workbenchActiveId,
  workbenchIsMaximized,
  workbenchOwner,
  workbenchPanes,
  type SideDraftPane,
  type WorkbenchPane,
} from "../../shared/panes";
import { markSeen, sidebarCollapsed } from "../sidebar/view";
import { LaunchComposer, LaunchPage } from "../newthread/LaunchPage";
import { StartComposer, type StartIds } from "../newthread/StartComposer";
import { Conversation } from "../thread/Conversation";
import { sideScope, ThreadScopeContext } from "../thread/scope";
import { ThreadResults } from "../thread/ThreadResults";
import { closePane, closePaneGroup, isSideChat, launch, launcherBlocked, launcherEntries, launcherKeys, bringToMainChat, newSideChat, paneThread, sendSideDraft, sideChatAnswer, sideChats, type LauncherKind } from "./actions";
import { describePane, paneBadge, terminalNumber, type ChatPane, type TerminalPane } from "./tabs";
import { DiffPanel } from "./DiffPanel";
import { BranchStatus } from "./BranchPicker";
import { SideChatState } from "./SideChats";
import { HistoryPanel } from "./HistoryPanel";
import { HtmlRenderPanel } from "../thread/HtmlRenderBlock";
import { browserEscape, browserPage, paneFor } from "./browser/state";
import { AssetPanel, downloadFile } from "../thread/openFile";
import { FilesPanel } from "./FilesPanel";
import { TerminalPanel } from "./TerminalPanel";
import { pullRequestTone } from "../thread/PullRequests";
import { PullRequestPanel } from "./PullRequestPanel";
import { WorkbenchToggle } from "./DetailsCard";
import { CrewPanel } from "./AgentCrew";
import { linkOwner } from "../workstream/actions";
import { displayOf } from "../workstream/chat/display";
import { BackButton } from "../workstream/parts";
import { ProjectPane, ProjectTabs } from "../workstream/ProjectPane";
import { LinkedItemsPanel } from "./LinkedItemsPanel";
import { IssuePanel } from "./IssuePanel";
import { PanelBar } from "../../ui/PanelBar";
import { cancelReviewConfirmation } from "../forge/confirmation";
import { addToComposer } from "../forge/handoff";
import { PullRequestDetail } from "../forge/PullRequestDetail";
import { pullRequestTarget, reviewEntryKey } from "../forge/targets";
import { openForgePage } from "../shell/navigation";
import { shortcuts } from "../../shared/shortcuts";
import { workbenchWidthValue } from "../../shared/layout";
import { scrollbarTheme } from "../../ui/scrollbar";

function filePane(pane: WorkbenchPane) {
  return pane.kind === "file" ? pane : null;
}

function chatPane(pane: WorkbenchPane) {
  return pane.kind === "chat" ? pane : null;
}

function openChatInMain(pane: ChatPane) {
  if (pane.threadId) openThread(pane.threadId, pane.envId);
}

function Unlinked(props: { text: string }) {
  return (
    <View class="items-start gap-2 p-4">
      <Txt tone="3">{props.text}</Txt>
      <Button label={t("workbench.linked")} variant="outline" onPress={() => openWorkbench("linked")} />
    </View>
  );
}

type ForgePane = Extract<WorkbenchPane, { kind: "pr" | "issue" | "linked" }>;

function activeForgePanes(pane: WorkbenchPane): ForgePane[] {
  return pane.kind === "linked" || pane.kind === "issue" || pane.kind === "pr" ? [pane] : [];
}

function ForgePanel(props: { thread: ThreadView; pane: ForgePane }) {
  const pane = props.pane;
  switch (pane.kind) {
    case "linked":
      return <LinkedItemsPanel thread={props.thread} />;
    case "issue":
      return (
        <If when={props.thread.issues.find((link) => link.url === pane.url)} else={<Unlinked text={t("issue.noLink")} />}>
          {(link) => <IssuePanel thread={props.thread} issue={link()} />}
        </If>
      );
    case "pr": {
      const owner = () => linkOwner(props.thread, pane.url);
      const pr = () => {
        const links = owner().pullRequests;
        const linked = links.find((link) => link.url === pane.url);
        if (linked) return linked;
        const anchor = links.find((link) => link.url === pane.stackAnchor);
        if (!anchor) return null;
        return { host: anchor.host, repository: anchor.repository, number: pane.number, url: pane.url, isDraft: false, watching: false, repairs: 0 };
      };
      const issueTarget = () => {
        const issue = props.thread.issues.find((item) => item.url === pane.issueAnchor);
        if (!issue) return;
        return pullRequestTarget(pane.url, { envId: props.thread.envId, projectId: props.thread.projectId,
          repository: issue.key.scope, host: issue.key.host, number: pane.number });
      };
      return (
        <If when={pr()} else={
          <If when={issueTarget()} else={<Unlinked text={t("pr.noLink")} />}>
            {(target) => <PullRequestDetail target={target()} allowWrite={!props.thread.archived}
              handoff={props.thread.archived ? undefined : (message) => addToComposer(props.thread, pane.url, pane.number, message)}
              url={pane.url} scopeKey={reviewEntryKey({ kind: "pullRequests", target: target(), url: pane.url })}
              readKey={() => JSON.stringify(target())} read={(section, cursor, key) => loadForgePullRequest(target(), section, cursor, key)}
              slots={{ closingMenu: () =>
                <MenuItem label={t("forge.viewAllPullRequests")} icon="arrow-right" testID="pr-view-all" onSelect={() => openForgePage("pullRequests")} />,
              }} />}
          </If>
        }>
          {(link) => <PullRequestPanel thread={owner()} pr={link()} />}
        </If>
      );
    }
  }
}

function tabTone(pane: WorkbenchPane) {
  if (pane.kind !== "pr") return undefined;
  const thread = currentThread();
  const current = thread && linkOwner(thread, pane.url).pullRequests.find((link) => link.url === pane.url);
  return current ? pullRequestTone(current) : undefined;
}

function tabTip(pane: WorkbenchPane) {
  if (pane.kind === "browser") return browserPage(pane).file || browserPage(pane).url || t("browser.title");
  if (pane.kind === "pr" || pane.kind === "issue") return pane.url;
  return filePane(pane)?.path ?? (chatPane(pane) ? describePane(pane).label : undefined);
}

function isTerminalPane(pane: WorkbenchPane): pane is TerminalPane {
  return pane.kind === "terminal";
}

function blockedTip(kind: LauncherKind) {
  const reason = launcherBlocked(kind);
  return reason ? <Tip label={reason} placement="bottom" /> : undefined;
}

function TabMenu(props: { pane: WorkbenchPane }) {
  return (
    <>
      <If when={chatPane(props.pane)}>
        {(pane) => <MenuItem label={t("workbench.openInMain")} disabled={!pane().threadId} onSelect={() => openChatInMain(pane())} />}
      </If>
      <If when={filePane(props.pane)}>
        {(pane) => (
          <>
            <If when={pane().preview}>
              <MenuItem label={t("workbench.keepOpen")} onSelect={() => pinPane(pane().id)} />
            </If>
            <If when={pane().asset} else={<>
              <MenuItem label={t("files.copyPath")} onSelect={() => copyText(absolutePath(currentThread(), pane().path), "path")} />
              <MenuItem label={t("files.copyRelativePath")} onSelect={() => copyText(pane().path, "relativePath")} />
            </>}>
              {(file) => <MenuItem label={t("files.download")} onSelect={() => void downloadFile(file())} />}
            </If>
          </>
        )}
      </If>
      <If when={props.pane.kind !== "changes" && props.pane.kind !== "files"}>
        <MenuSeparator />
      </If>
      <MenuItem label={t("workbench.close")} testID="tab-menu-close" onSelect={() => void closePane(props.pane)} />
      <MenuItem label={t("workbench.closeOthers")} disabled={workbenchPanes().length < 2} onSelect={() => void closePaneGroup("others", props.pane.id)} />
      <MenuItem
        label={t("workbench.closeRight")}
        disabled={workbenchPanes().findIndex((pane) => pane.id === props.pane.id) === workbenchPanes().length - 1}
        onSelect={() => void closePaneGroup("right", props.pane.id)}
      />
      <MenuItem label={t("workbench.closeAll")} onSelect={() => void closePaneGroup("all", props.pane.id)} />
    </>
  );
}

function LaunchItems(props: { testPrefix: string }) {
  return (
    <>
      <Each of={launcherEntries()} key={(entry) => entry.kind}>
        {(entry) => (
          <MenuItem
            label={entry().label()}
            icon={entry().icon}
            disabled={launcherBlocked(entry().kind) !== null}
            testID={`${props.testPrefix}-${entry().kind}`}
            trailing={<Kbd keys={entry().key.toUpperCase()} />}
            onSelect={() => launch(entry().kind)}
          />
        )}
      </Each>
      <MenuSeparator />
      <MenuItem label={t("workbench.reopenClosed")} disabled={!canReopenPane()} trailing={<Kbd keys={shortcuts.reopenPane} />} onSelect={reopenClosedPane} />
    </>
  );
}

const projectThread = () => {
  const thread = currentThread();
  return thread?.workstream ? thread : undefined;
};

function MaximizeButton() {
  const label = () => (workbenchIsMaximized() ? t("workbench.restore") : t("workbench.maximize"));
  return (
    <If when={workbenchIsMaximized() && projectThread()} else={
      <IconButton icon={workbenchIsMaximized() ? "minimize" : "maximize"} label={label()} tip={{ shortcut: shortcuts.maximize }} onPress={toggleWorkbenchMaximized} testID="maximize-workbench" />
    }>
      <Button icon="minimize" label={t("workstream.showChat")} testID="maximize-workbench" onPress={toggleWorkbenchMaximized} />
    </If>
  );
}

const besideProject = () => workbenchPanes().filter((pane) => pane.kind !== "workstream");
const projectAlone = () => (besideProject().length === 0 && activeWorkbenchPane()?.kind === "workstream" ? projectThread() : undefined);

function Strip() {
  const project = projectThread;
  const tabs = () => (project() ? besideProject() : workbenchPanes());
  const alone = projectAlone;
  const Tabs = (props: { project: ThreadView }) => (
    <ProjectTabs project={props.project} active={activeWorkbenchPane()?.kind === "workstream"} beside={alone() === undefined} onOpen={() => openWorkbench("workstream")} />
  );
  return (
    <View class="shrink-0" classList={{ "relative border-b border-line-1": alone() === undefined, "absolute inset-x-0 top-0 z-20 pointer-events-box-none": alone() !== undefined }}>
      <TitleBar pill={alone() !== undefined} left={isNarrow() || (workbenchIsMaximized() && sidebarCollapsed())} right>
        <ControlRow height={28} spacing="mixed" fit="grow" class="h-full">
          <If when={alone()} else={<If when={project()}>{(thread) => <Tabs project={thread()} />}</If>}>
            {(thread) => <BackButton floating project={thread()} />}
          </If>
          <SortableTabs items={tabs()} keyOf={(pane) => pane.id} active={workbenchActiveId()} identity={workbenchOwner()} testID="workbench-tabs" onOrder={orderPanes}>
            {(pane, dragging) => (
              <ContextMenu
                trigger={
                  <PanelTab
                    testID={describePane(pane()).testID}
                    icon={describePane(pane()).icon}
                    file={filePane(pane())?.path}
                    iconTone={tabTone(pane())}
                    label={describePane(pane()).label}
                    closeLabel={t("workbench.close")}
                    preview={filePane(pane())?.preview ?? false}
                    badge={paneBadge(pane())}
                    selected={workbenchActiveId() === pane().id}
                    dragging={dragging()}
                    tooltip={tabTip(pane())}
                    onPress={() => selectWorkbenchPane(pane().id)}
                    onClose={() => void closePane(pane())}
                  />
                }
              >
                <TabMenu pane={pane()} />
              </ContextMenu>
            )}
          </SortableTabs>
          <If when={!project()}>
            <Menu label={t("workbench.openPanel")} trigger={<MenuIconTrigger icon="plus" testID="workbench-add-trigger" />}>
              <LaunchItems testPrefix="add" />
            </Menu>
          </If>
        </ControlRow>
        <ControlRow height={28}>
          <If when={alone()} else={<><MaximizeButton /><WorkbenchToggle /></>}>
            <ControlRow height={28} spacing="buttons">
              <If when={workbenchIsMaximized()}><FloatingIconButton icon="minimize" label={t("workstream.showChat")} tip={{ shortcut: shortcuts.maximize }} testID="maximize-workbench" onPress={toggleWorkbenchMaximized} /></If>
              <FloatingIconButton icon="close" label={t("workbench.hide")} tip={{ shortcut: shortcuts.workbench }} testID="close-workbench" onPress={hideWorkbench} />
            </ControlRow>
          </If>
        </ControlRow>
      </TitleBar>
      <If when={alone()}>{(thread) => <View class="absolute inset-0 items-center justify-center px-12 pointer-events-box-none"><Tabs project={thread()} /></View>}</If>
    </View>
  );
}

function Launcher() {
  keymap.bind(
    launcherKeys(),
    { when: "notEditing" },
  );
  return (
    <View testID="workbench-launcher" class="min-h-0 flex-1 items-center justify-center p-6">
      <View class="w-full max-w-65 gap-0.5">
        <View class="items-center pb-2">
          <Txt weight="medium">{t("workbench.openPanel")}</Txt>
        </View>
        <Each of={launcherEntries()} key={(entry) => entry.kind}>
          {(entry) => (
            <Pressable
              shape="option"
              label={entry().label()}
              disabled={launcherBlocked(entry().kind) !== null}
              tooltip={blockedTip(entry().kind)}
              testID={`launch-${entry().kind}`}
              onPress={() => launch(entry().kind)}
            >
              <Icon name={entry().icon} tone="3" hoverTone="1" />
              <Txt tone="2" hoverTone="1" grow>
                {entry().label()}
              </Txt>
              <Kbd keys={entry().key.toUpperCase()} />
            </Pressable>
          )}
        </Each>
      </View>
    </View>
  );
}

const sideIds: StartIds = {
  input: "side-composer-input", bar: "side-composer-bar", plus: "side-plus-menu", send: "side-send", controls: "side-composer-controls", menu: "side-agent-menu", agent: "side-agent",
};

function SideDraft(props: { pane: SideDraftPane; parent: ThreadView }) {
  const launch = () => launchOf(props.pane.launch());
  const branch = () => <BranchStatus thread={props.parent} testID="side-composer-branch-picker" slotted={false} />;
  return (
    <If when={launch()} else={<>
      <View class="min-h-0 flex-1" />
      <View class={`w-full shrink-0 self-center pb-3 ${composerGutter}`} style={{ maxWidth: chatColumn() }}>
        <StartComposer envId={props.pane.envId} draftKey={props.pane.draftKey} project={projectOf(props.parent)} filesFrom={props.parent.threadId}
          model={props.pane.model() ?? threadModel(props.parent)} permission={props.pane.permission() ?? props.parent.permissionMode}
          permissionCeiling={props.parent.permissionMode} agentLockReason={t("agent.childLocked")} placeholder={t("composer.followUp")} ids={sideIds} statusLeading={branch()}
          onChoose={props.pane.model.set} onPermission={props.pane.permission.set} onSend={(text) => sendSideDraft(props.pane, props.parent, text)} />
      </View>
    </>}>
      {(started) => <>
        <LaunchPage launch={started()} />
        <View class={`w-full shrink-0 self-center pb-3 ${composerGutter}`} style={{ maxWidth: chatColumn() }}>
          <LaunchComposer launch={started()} autoFocus={untracked(props.pane.focused)} statusLeading={branch()} />
        </View>
      </>}
    </If>
  );
}

function SideChatTitle(props: { pane: ChatPane }) {
  const title = () => describePane(props.pane).label;
  const chats = () => sideChats(currentThread());
  const listed = () => isSideChat(paneThread(props.pane)) || props.pane.threadId === null;
  const others = () => listed() && chats().some((chat) => chat.threadId !== props.pane.threadId);
  return (
    <If when={others()} else={<View class="min-w-0 flex-1 pl-2"><Txt size="small" tone="2" lines={1} testID="side-chat-title">{title()}</Txt></View>}>
      <View class="min-w-0 flex-1 items-start">
        <Menu label={t("sideChat.list")} trigger={<MenuTrigger variant="toolbar" label={title()} testID="side-chat-title" />}>
          <Scroll scrollbar={scrollbarTheme} smoothWheel class="max-h-65">
            <Each of={chats()} key={threadKey}>
              {(chat) => (
                <MenuItem label={chat().title || t("sideChat.untitled")} checkable checked={chat().threadId === props.pane.threadId}
                  trailing={<SideChatState thread={chat()} />}
                  testID={`side-chat-choice-${chat().threadId}`} onSelect={() => openSideChat(chat().threadId, chat().envId)} />
              )}
            </Each>
          </Scroll>
          <MenuSeparator />
          <MenuItem icon="plus" label={t("sideChat.new")} testID="side-chat-new" disabled={launcherBlocked("side") !== null} onSelect={newSideChat} />
        </Menu>
      </View>
    </If>
  );
}

function SideChat(props: { pane: ChatPane }) {
  const thread = () => paneThread(props.pane);
  const draft = () => props.pane.threadId === null ? props.pane : undefined;
  const side = () => !!draft() || isSideChat(thread());
  watch(thread, (current) => { if (current) markSeen(current); });
  return (
    <ThreadScopeContext.Provider value={sideScope}>
      <View
        testID="side-chat"
        class={`relative h-full min-h-0 min-w-0 flex-1 flex-col bg-background ${readingPane}`}
        onFocusIn={() => draft()?.focused.set(true)} onFocusOut={() => draft()?.focused.set(false)}
      >
        <ThreadResults>
          <PanelBar>
            <SideChatTitle pane={props.pane} />
            <If when={side()}>
              <IconButton
                icon="reply"
                size="small"
                label={t("sideChat.bringBack")}
                tip={{ detail: t("sideChat.bringBackDetail") }}
                disabled={!!draft() || !sideChatAnswer()}
                onPress={() => bringToMainChat(describePane(props.pane).label)}
                testID="side-chat-bring-back"
              />
            </If>
            <If when={thread()?.cloudUrl}>
              {(url) => <IconButton icon="cloud" size="small" label={t("agent.openCloudPage")} tip testID="side-chat-cloud" onPress={() => void openUrl(url())} />}
            </If>
            <If when={!side()}>
              <IconButton
                icon="external"
                size="small"
                label={t("workbench.openInMain")}
                tip
                onPress={() => openChatInMain(props.pane)}
                testID="side-chat-open-main"
              />
            </If>
          </PanelBar>
          <If when={side()}>
            <View class="shrink-0 flex-row items-center gap-2 px-4 pt-3" testID="side-chat-context">
              <View class="h-px flex-1 bg-line-1" />
              <Txt size="small" tone="4">
                {t("sideChat.context")}
              </Txt>
              <View class="h-px flex-1 bg-line-1" />
            </View>
          </If>
          <If when={draft()} else={<>
            <Conversation display={displayOf(thread())} />
            <View class={`w-full shrink-0 self-center pb-3 ${composerGutter}`} style={{ maxWidth: chatColumn() }}>
              <Composer />
            </View>
          </>}>
            {(pane) => <If when={currentThread()}>{(parent) => <SideDraft pane={pane()} parent={parent()} />}</If>}
          </If>
        </ThreadResults>
      </View>
    </ThreadScopeContext.Provider>
  );
}

function trackLinkedTargets() {
  watch(() => {
    const thread = currentThread();
    const pane = activeWorkbenchPane();
    if (!thread || !pane || !isOnline(thread.envId) || threadKey(thread) !== workbenchOwner()) return null;
    if (pane.kind === "issue" && !thread.issues.some((issue) => issue.url === pane.url)) return pane.id;
    if (pane.kind === "pr" && !thread.gitStatus?.prLookupFailed &&
      !linkOwner(thread, pane.url).pullRequests.some((pr) => pr.url === pane.url || pr.url === pane.stackAnchor)
      && !thread.issues.some((issue) => issue.url === pane.issueAnchor)) return pane.id;
    return null;
  }, (id) => {
    if (!id) return;
    openWorkbench("linked");
    closeWorkbenchPane(id);
    forgetPane(id);
  });
}

export function Workbench() {
  trackLinkedTargets();
  keymap.bind(shortcuts.close, () => {
    if (cancelReviewConfirmation() || browserEscape()) return;
    if (workbenchIsMaximized()) toggleWorkbenchMaximized();
    else hideWorkbench();
  }, { when: "notEditing" });
  const width = signal(workbenchWidthValue());
  return (
    <View testID="workbench" class="relative w-full flex-col bg-background" classList={{ "min-h-0 flex-1": !paneFor(activeWorkbenchPane()) }} onLayout={({ bounds }) => width.set(bounds.size.width)}>
      <Strip />
      <If when={activeWorkbenchPane()} else={<Launcher />}>
        {(pane) => (
          <>
            <If when={pane().kind === "changes"}>
              <DiffPanel width={width()} />
            </If>
            <If when={workbenchPanes().some((entry) => entry.kind === "history")}>
              <HistoryPanel active={pane().kind === "history"} />
            </If>
            <If when={pane().kind === "files" || pane().kind === "file"}>
              <If when={filePane(pane())?.asset} else={<FilesPanel path={filePane(pane())?.path ?? null} width={width()} />}>
                {(asset) => <AssetPanel subject={asset()} source={filePane(pane())?.source} />}
              </If>
            </If>
            <If when={currentThread()}>
              {(thread) => (
                <>
                  <If when={pane().kind === "crew"}><CrewPanel thread={thread()} /></If>
                  <If when={pane().kind === "workstream" && thread().workstream}><ProjectPane project={thread()} inset={projectAlone() ? pillBarHeight() : 0} /></If>
                  <Each of={activeForgePanes(pane())} key={(entry) => `${threadKey(thread())}/${entry.id}`}>
                    {(entry) => <ForgePanel thread={thread()} pane={entry()} />}
                  </Each>
                </>
              )}
            </If>
            <Each of={workbenchPanes().flatMap((entry) => entry.id === pane().id && entry.kind === "render" ? [entry] : [])} key={(entry) => entry.id}>
              {(result) => <HtmlRenderPanel pane={result()} />}
            </Each>
            <Each of={workbenchPanes().filter(isTerminalPane)} key={paneViewKey}>
              {(terminal) => (
                <If when={terminal().id === pane().id}>
                  <TerminalPanel
                    envId={currentThread()?.envId ?? LOCAL}
                    threadId={currentThread()?.threadId ?? ""}
                    pane={terminal()}
                    terminalNumber={terminalNumber(terminal().id)}
                  />
                </If>
              )}
            </Each>
            <If when={chatPane(pane())}>
              {(chat) => <SideChat pane={chat()} />}
            </If>
          </>
        )}
      </If>
    </View>
  );
}
