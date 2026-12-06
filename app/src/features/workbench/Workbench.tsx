import { keymap, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { allThreads, approvals, rootOf } from "../../store/session";
import { currentThread, openThread } from "../../store/selection";
import type { ThreadView } from "../../store/types";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import type { IconName } from "../../ui/icons";
import { Kbd } from "../../ui/Kbd";
import { columnWidth, composerOverhang, readingGutter } from "../../ui/layout";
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
import { Conversation } from "../thread/Conversation";
import { sideScope, ThreadScopeContext } from "../thread/scope";
import { closePane, isSideChat, launch, launcherBlocked, launcherEntries, bringToMainChat, sideChatAnswer } from "./actions";
import { DiffPanel } from "./DiffPanel";
import { FilesPanel } from "./FilesPanel";
import { TerminalPanel } from "./TerminalPanel";
import { PanelBar } from "../../ui/PanelBar";

function threadOf(pane: WorkbenchPane): ThreadView | undefined {
  if (pane.kind !== "chat") return undefined;
  return allThreads().find((thread) => thread.threadId === pane.threadId && thread.envId === pane.envId);
}

function baseName(path: string): string {
  const parts = path.split("/");
  return parts[parts.length - 1] || path;
}

function paneIcon(pane: WorkbenchPane): IconName {
  if (pane.kind === "changes") return "diff";
  if (pane.kind === "files") return "folder";
  if (pane.kind === "file") return "file";
  if (pane.kind === "terminal") return "terminal";
  return isSideChat(threadOf(pane)) ? "chat" : "agent";
}

export function paneLabel(pane: WorkbenchPane): string {
  if (pane.kind === "changes") return t("workbench.diff");
  if (pane.kind === "files") return t("workbench.files");
  if (pane.kind === "file") return baseName(pane.path);
  if (pane.kind === "terminal") return terminalTitle(pane.terminalId);
  const thread = threadOf(pane);
  if (thread?.title) return thread.title;
  return isSideChat(thread) ? t("sideChat.untitled") : t("chip.subagent");
}

const terminalTitles = signal<Map<string, string>>(new Map());

export function setTerminalTitle(terminalId: string, title: string) {
  terminalTitles.update((current) => new Map(current).set(terminalId, title));
}

function terminalNumber(terminalId: string): number {
  const index = workbenchPanes().filter((pane) => pane.kind === "terminal").findIndex((pane) => pane.kind === "terminal" && pane.terminalId === terminalId);
  return Math.max(index, 0) + 1;
}

function terminalTitle(terminalId: string): string {
  const named = terminalTitles().get(terminalId);
  if (named) return named;
  return t("terminal.numbered", { n: terminalNumber(terminalId) });
}

function paneBadge(pane: WorkbenchPane): "attention" | "busy" | null {
  if (pane.kind !== "chat") return null;
  if (threadOf(pane)?.pendingRequest || approvals().some((approval) => approval.threadId === pane.threadId && approval.envId === pane.envId)) return "attention";
  return threadOf(pane)?.busy ? "busy" : null;
}

function paneTestId(pane: WorkbenchPane): string {
  if (pane.kind === "changes") return "tab-changes";
  if (pane.kind === "files") return "tab-files";
  if (pane.kind === "file") return `tab-file-${pane.path}`;
  if (pane.kind === "terminal") return `tab-terminal-${pane.terminalId}`;
  return `tab-chat-${pane.threadId}`;
}

function TabMenu(props: { pane: WorkbenchPane }) {
  const root = () => rootOf(currentThread());
  return (
    <>
      <If when={props.pane.kind === "chat" ? props.pane : null}>
        {(pane) => <MenuItem label={t("workbench.openInMain")} onSelect={() => openThread(pane().threadId, pane().envId)} />}
      </If>
      <If when={props.pane.kind === "file" ? props.pane : null}>
        {(pane) => (
          <>
            <If when={pane().preview}>
              <MenuItem label={t("workbench.keepOpen")} onSelect={() => pinPane(pane().id)} />
            </If>
            <MenuItem label={t("files.copyPath")} onSelect={() => copyText(root() ? `${root()}/${pane().path}` : pane().path)} />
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
      <MenuItem label={t("workbench.reopenClosed")} disabled={!canReopenPane()} trailing={<Kbd keys="mod+shift+t" />} onSelect={reopenClosedPane} />
    </>
  );
}

function Strip() {
  return (
    <View class="shrink-0 border-b border-line-1">
      <TitleBar>
        <Scroll horizontal class="min-w-0 flex-1" contentClass="flex-row items-center gap-0.5" scrollbar={false}>
          <Each of={workbenchPanes()} key={(pane) => pane.id}>
            {(pane) => (
              <ContextMenu
                trigger={
                  <PanelTab
                    testID={paneTestId(pane())}
                    icon={paneIcon(pane())}
                    label={paneLabel(pane())}
                    closeLabel={t("workbench.close")}
                    preview={pane().kind === "file" && (pane() as { preview: boolean }).preview}
                    badge={paneBadge(pane())}
                    selected={workbenchActiveId() === pane().id}
                    tooltip={<Tip label={pane().kind === "file" ? (pane() as { path: string }).path : paneLabel(pane())} placement="bottom" />}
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
          tooltip={
            <Tip label={workbenchIsMaximized() ? t("workbench.restore") : t("workbench.maximize")} shortcut="mod+alt+e" placement="bottom" />
          }
          onPress={toggleWorkbenchMaximized}
          testID="maximize-workbench"
        />
        <IconButton
          icon="workbench"
          selected
          label={t("workbench.hide")}
          tooltip={<Tip label={t("workbench.hide")} shortcut="mod+alt+b" placement="bottom" />}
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
              tooltip={launcherBlocked(entry().kind) ? <Tip label={launcherBlocked(entry().kind)!} placement="bottom" /> : undefined}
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

function SideChat(props: { pane: Extract<WorkbenchPane, { kind: "chat" }> }) {
  const gutter = signal(21);
  const thread = () => threadOf(props.pane);
  return (
    <ThreadScopeContext.Provider value={sideScope}>
      <View
        testID="side-chat"
        class="h-full min-h-0 min-w-0 flex-1 flex-col bg-background"
        onLayout={({ bounds }) => gutter.set(readingGutter(bounds.size.width))}
      >
        <PanelBar>
          <Txt size="small" tone="2" lines={1} grow testID="side-chat-title">
            {paneLabel(props.pane)}
          </Txt>
          <If when={isSideChat(thread())}>
            <IconButton
              icon="reply"
              size={28}
              iconSize={14}
              label={t("sideChat.bringBack")}
              tooltip={<Tip label={t("sideChat.bringBack")} detail={t("sideChat.bringBackDetail")} placement="bottom" />}
              disabled={sideChatAnswer().length === 0}
              onPress={() => bringToMainChat(paneLabel(props.pane))}
              testID="side-chat-bring-back"
            />
          </If>
          <If when={!isSideChat(thread())}>
            <IconButton
              icon="external"
              size={28}
              iconSize={14}
              label={t("workbench.openInMain")}
              tooltip={<Tip label={t("workbench.openInMain")} placement="bottom" />}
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
            <If when={pane().kind === "files" || pane().kind === "file"}>
              <FilesPanel path={pane().kind === "file" ? (pane() as Extract<WorkbenchPane, { kind: "file" }>).path : null} />
            </If>
            <Each of={workbenchPanes().filter((candidate) => candidate.kind === "terminal")} key={(candidate) => candidate.id}>
              {(terminal) => (
                <If when={terminal().id === pane().id}>
                  <TerminalPanel
                    threadId={currentThread()?.threadId ?? ""}
                    terminalId={(terminal() as Extract<WorkbenchPane, { kind: "terminal" }>).terminalId}
                    terminalNumber={terminalNumber((terminal() as Extract<WorkbenchPane, { kind: "terminal" }>).terminalId)}
                    active
                    onReopen={(next) => replaceTerminalPane((terminal() as Extract<WorkbenchPane, { kind: "terminal" }>).terminalId, next.terminalId)}
                  />
                </If>
              )}
            </Each>
            <If when={pane().kind === "chat" ? (pane() as Extract<WorkbenchPane, { kind: "chat" }>) : null}>
              {(chat) => <SideChat pane={chat()} />}
            </If>
          </>
        )}
      </If>
    </View>
  );
}
