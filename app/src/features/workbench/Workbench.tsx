import { keymap, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { absolutePath, LOCAL, threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { currentThread, openThread } from "../../store/selection";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Kbd } from "../../ui/Kbd";
import { columnWidth, composerOverhang, isNarrow, readingGutter } from "../../ui/layout";
import { ContextMenu, Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { PanelTab } from "../../ui/PanelTab";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { TitleBar } from "../../ui/TitleBar";
import { Txt } from "../../ui/Txt";
import { Composer } from "../composer/Composer";
import { copyText } from "../../shared/feedback";
import {
  activeWorkbenchPane,
  canReopenPane,
  closeAllPanes,
  closeOtherPanes,
  closePanesRightOf,
  hideWorkbench,
  openWorkbench,
  pinPane,
  replaceTerminalPane,
  reopenClosedPane,
  selectWorkbenchPane,
  toggleWorkbenchMaximized,
  workbenchActiveId,
  workbenchIsMaximized,
  workbenchPanes,
  type WorkbenchPane,
} from "../../shared/panes";
import { sidebarCollapsed } from "../sidebar/view";
import { Conversation } from "../thread/Conversation";
import { sideScope, ThreadScopeContext } from "../thread/scope";
import { closePane, isSideChat, launch, launcherBlocked, launcherEntries, bringToMainChat, paneThread, sideChatAnswer, type LauncherKind } from "./actions";
import { describePane, paneBadge, terminalNumber, type ChatPane, type TerminalPane } from "./tabs";
import { DiffPanel } from "./DiffPanel";
import { HistoryPanel } from "./HistoryPanel";
import { FilesPanel } from "./FilesPanel";
import { TerminalPanel } from "./TerminalPanel";
import { pullRequestTone } from "../thread/PullRequests";
import { PullRequestPanel } from "./PullRequestPanel";
import { LinkedItemsPanel } from "./LinkedItemsPanel";
import { IssuePanel } from "./IssuePanel";
import { PanelBar } from "../../ui/PanelBar";
import { shortcuts } from "../../shared/shortcuts";

function filePane(pane: WorkbenchPane) {
  return pane.kind === "file" ? pane : null;
}

function chatPane(pane: WorkbenchPane) {
  return pane.kind === "chat" ? pane : null;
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
      const pr = () => {
        const links = props.thread.pullRequests;
        const linked = links.find((link) => link.url === pane.url);
        if (linked) return linked;
        const anchor = links.find((link) => link.url === pane.stackAnchor);
        if (!anchor) return null;
        return { host: anchor.host, repository: anchor.repository, number: pane.number, url: pane.url, isDraft: false, watching: false };
      };
      return (
        <If when={pr()} else={<Unlinked text={t("pr.noLink")} />}>
          {(link) => <PullRequestPanel thread={props.thread} pr={link()} />}
        </If>
      );
    }
  }
}

function tabTone(pane: WorkbenchPane) {
  if (pane.kind !== "pr") return undefined;
  const current = currentThread()?.pullRequests.find((link) => link.url === pane.url);
  return current ? pullRequestTone(current) : undefined;
}

function tabTip(pane: WorkbenchPane) {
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
        {(pane) => <MenuItem label={t("workbench.openInMain")} onSelect={() => openThread(pane().threadId, pane().envId)} />}
      </If>
      <If when={filePane(props.pane)}>
        {(pane) => (
          <>
            <If when={pane().preview}>
              <MenuItem label={t("workbench.keepOpen")} onSelect={() => pinPane(pane().id)} />
            </If>
            <MenuItem label={t("files.copyPath")} onSelect={() => copyText(absolutePath(currentThread(), pane().path))} />
            <MenuItem label={t("files.copyRelativePath")} onSelect={() => copyText(pane().path)} />
          </>
        )}
      </If>
      <If when={props.pane.kind !== "changes" && props.pane.kind !== "files"}>
        <MenuSeparator />
      </If>
      <MenuItem label={t("workbench.close")} testID="tab-menu-close" onSelect={() => void closePane(props.pane)} />
      <MenuItem label={t("workbench.closeOthers")} disabled={workbenchPanes().length < 2} onSelect={() => closeOtherPanes(props.pane.id)} />
      <MenuItem
        label={t("workbench.closeRight")}
        disabled={workbenchPanes().findIndex((pane) => pane.id === props.pane.id) === workbenchPanes().length - 1}
        onSelect={() => closePanesRightOf(props.pane.id)}
      />
      <MenuItem label={t("workbench.closeAll")} onSelect={closeAllPanes} />
    </>
  );
}

function LaunchItems(props: { testPrefix: string }) {
  return (
    <>
      <Each of={launcherEntries} key={(entry) => entry.kind}>
        {(entry) => (
          <MenuItem
            label={entry().label()}
            icon={entry().icon}
            description={launcherBlocked(entry().kind) ?? undefined}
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

function Strip() {
  return (
    <View class="shrink-0 border-b border-line-1">
      <TitleBar left={isNarrow() || (workbenchIsMaximized() && sidebarCollapsed())} right>
        <Scroll horizontal class="min-w-0 flex-1" contentClass="flex-row items-center gap-0.5" scrollbar={false}>
          <Each of={workbenchPanes()} key={(pane) => pane.id}>
            {(pane) => (
              <ContextMenu
                trigger={
                  <PanelTab
                    testID={describePane(pane()).testID}
                    icon={describePane(pane()).icon}
                    iconTone={tabTone(pane())}
                    label={describePane(pane()).label}
                    closeLabel={t("workbench.close")}
                    preview={filePane(pane())?.preview ?? false}
                    badge={paneBadge(pane())}
                    selected={workbenchActiveId() === pane().id}
                    tooltip={tabTip(pane())}
                    onPress={() => selectWorkbenchPane(pane().id)}
                    onClose={() => void closePane(pane())}
                  />
                }
              >
                <TabMenu pane={pane()} />
              </ContextMenu>
            )}
          </Each>
          <Menu
            label={t("workbench.openPanel")}
            width="narrow"
            testID="workbench-add"
            trigger={<MenuIconTrigger icon="plus" size={26} testID="workbench-add-trigger" />}
          >
            <LaunchItems testPrefix="add" />
          </Menu>
        </Scroll>
        <IconButton
          icon={workbenchIsMaximized() ? "minimize" : "maximize"}
          label={workbenchIsMaximized() ? t("workbench.restore") : t("workbench.maximize")}
          tip={{ shortcut: shortcuts.maximize }}
          onPress={toggleWorkbenchMaximized}
          testID="maximize-workbench"
        />
        <IconButton
          icon="workbench-on"
          label={t("workbench.hide")}
          tip={{ shortcut: shortcuts.workbench }}
          onPress={hideWorkbench}
          testID="close-workbench"
        />
      </TitleBar>
    </View>
  );
}

function Launcher() {
  keymap.bind(
    Object.fromEntries(launcherEntries.map((entry) => [entry.key, () => launch(entry.kind)])),
    { when: "notEditing" },
  );
  return (
    <View testID="workbench-launcher" class="min-h-0 flex-1 items-center justify-center p-6">
      <View class="w-full max-w-[260px] gap-0.5">
        <View class="items-center pb-2">
          <Txt weight="medium">{t("workbench.openPanel")}</Txt>
        </View>
        <Each of={launcherEntries} key={(entry) => entry.kind}>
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

function SideChat(props: { pane: ChatPane }) {
  const gutter = signal(21);
  const thread = () => paneThread(props.pane);
  return (
    <ThreadScopeContext.Provider value={sideScope}>
      <View
        testID="side-chat"
        class="h-full min-h-0 min-w-0 flex-1 flex-col bg-background"
        onLayout={({ bounds }) => gutter.set(readingGutter(bounds.size.width))}
      >
        <PanelBar>
          <Txt size="small" tone="2" lines={1} grow testID="side-chat-title">
            {describePane(props.pane).label}
          </Txt>
          <If when={isSideChat(thread())}>
            <IconButton
              icon="reply"
              iconSize={14}
              label={t("sideChat.bringBack")}
              tip={{ detail: t("sideChat.bringBackDetail") }}
              disabled={sideChatAnswer().length === 0}
              onPress={() => bringToMainChat(describePane(props.pane).label)}
              testID="side-chat-bring-back"
            />
          </If>
          <If when={!isSideChat(thread())}>
            <IconButton
              icon="external"
              iconSize={14}
              label={t("workbench.openInMain")}
              tip
              onPress={() => openThread(props.pane.threadId, props.pane.envId)}
              testID="side-chat-open-main"
            />
          </If>
        </PanelBar>
        <If when={isSideChat(thread())}>
          <View class="shrink-0 flex-row items-center gap-2 px-4 pt-3" testID="side-chat-context">
            <View class="h-px flex-1 bg-line-1" />
            <Txt size="small" tone="4">
              {t("sideChat.context")}
            </Txt>
            <View class="h-px flex-1 bg-line-1" />
          </View>
        </If>
        <Conversation gutter={gutter()} />
        <View
          class="w-full shrink-0 self-center pb-3"
          style={{ maxWidth: columnWidth, paddingHorizontal: Math.max(8, gutter() - composerOverhang) }}
        >
          <Composer />
        </View>
      </View>
    </ThreadScopeContext.Provider>
  );
}

export function Workbench() {
  const width = signal(540);
  return (
    <View testID="workbench" class="h-full w-full flex-col bg-background" onLayout={({ bounds }) => width.set(bounds.size.width)}>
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
              <FilesPanel path={filePane(pane())?.path ?? null} />
            </If>
            <If when={currentThread()}>
              {(thread) => (
                <Each of={activeForgePanes(pane())} key={(entry) => `${threadKey(thread())}/${entry.id}`}>
                  {(entry) => <ForgePanel thread={thread()} pane={entry()} />}
                </Each>
              )}
            </If>
            <Each of={workbenchPanes().filter(isTerminalPane)} key={(candidate) => candidate.id}>
              {(terminal) => (
                <If when={terminal().id === pane().id}>
                  <TerminalPanel
                    envId={currentThread()?.envId ?? LOCAL}
                    threadId={currentThread()?.threadId ?? ""}
                    terminalId={terminal().terminalId}
                    terminalNumber={terminalNumber(terminal().terminalId)}
                    onReopen={(next) => replaceTerminalPane(terminal().terminalId, next.terminalId)}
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
