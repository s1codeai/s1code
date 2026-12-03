import { effect, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { currentItemIds, item, threads, type ItemView } from "../../store/client";
import { IconButton } from "../../ui/IconButton";
import type { IconName } from "../../ui/icons";
import { columnWidth, composerOverhang, readingGutter } from "../../ui/layout";
import { Tab, Tabs } from "../../ui/Tabs";
import { Tip } from "../../ui/Tip";
import { TitleBar } from "../../ui/TitleBar";
import { Txt } from "../../ui/Txt";
import { Composer } from "../composer/Composer";
import {
  activeWorkbenchPane,
  closeWorkbenchPane,
  selectedFile,
  selectWorkbenchPane,
  toggleWorkbenchMaximized,
  workbenchActiveId,
  workbenchIsMaximized,
  workbenchPanes,
  type WorkbenchPane,
} from "../shell/state";
import { Conversation } from "../thread/Conversation";
import { DiffBlock } from "../thread/DiffBlock";
import { FileRow } from "../thread/FileList";
import { fileChanges } from "../thread/rows";
import { sideScope, ThreadScopeContext } from "../thread/scope";
import { FilesPanel, refreshFiles } from "./FilesPanel";

function Changes() {
  const values = () => currentItemIds().map((id) => item(id)).filter((value): value is ItemView => value !== undefined);
  const files = () => fileChanges(values());
  const current = () => files().find((file) => file.path === selectedFile()) ?? files()[0];
  const hunks = () => {
    const file = current();
    if (!file) return [];
    return file.itemIds.flatMap((id) => item(id)?.hunks ?? []);
  };
  return (
    <Scroll class="min-h-0 flex-1" testID="workbench-body">
      <If
        when={files().length > 0}
        else={
          <View class="items-center p-6">
            <Txt tone="3">{t("workbench.noChanges")}</Txt>
          </View>
        }
      >
        <View class="border-b border-line-1 p-2">
          <Each of={files()} key={(file) => file.path}>
            {(file) => <FileRow file={file()} />}
          </Each>
        </View>
        <View class="px-2 py-1">
          <DiffBlock hunks={hunks()} testID="workbench-diff" />
        </View>
      </If>
    </Scroll>
  );
}

function SideChat() {
  const gutter = signal(21);
  return (
    <ThreadScopeContext.Provider value={sideScope}>
      <View
        testID="side-chat"
        class="h-full min-h-0 min-w-0 flex-1 flex-col bg-background"
        onLayout={({ bounds }) => gutter.set(readingGutter(bounds.size.width))}
      >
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

function paneIcon(pane: WorkbenchPane): IconName {
  if (pane.kind === "changes") return "diff";
  if (pane.kind === "files") return "folder";
  return "chat";
}

function paneLabel(pane: WorkbenchPane): string {
  if (pane.kind === "changes") return t("chip.changes");
  if (pane.kind === "files") return t("chip.files");
  return threads().find((candidate) => candidate.threadId === pane.threadId && candidate.envId === pane.envId)?.title || t("chip.subagent");
}

function paneTestId(pane: WorkbenchPane): string {
  if (pane.kind === "changes") return "tab-changes";
  if (pane.kind === "files") return "tab-files";
  return `tab-chat-${pane.threadId}`;
}

export function Workbench() {
  const width = signal(420);
  const compactTabs = () => workbenchPanes().length > 1 && width() < 520;
  const wideFiles = () => workbenchIsMaximized() || width() > 640;
  effect(() => {
    if (activeWorkbenchPane()?.kind === "files") refreshFiles();
  });
  return (
    <View
      testID="workbench"
      class="h-full w-full flex-col bg-background"
      onLayout={({ bounds }) => width.set(bounds.size.width)}
    >
      <View class="shrink-0 border-b border-line-1">
        <TitleBar>
          <View class="min-w-0 flex-1">
            <Tabs label={t("workbench.sections")}>
              <Each of={workbenchPanes()} key={(pane) => pane.id}>
                {(pane) => (
                  <Tab
                    testID={paneTestId(pane())}
                    icon={paneIcon(pane())}
                    label={paneLabel(pane())}
                    compact={compactTabs()}
                    selected={workbenchActiveId() === pane().id}
                    onPress={() => selectWorkbenchPane(pane().id)}
                  />
                )}
              </Each>
            </Tabs>
          </View>
          <IconButton
            icon={workbenchIsMaximized() ? "minimize" : "maximize"}
            label={workbenchIsMaximized() ? t("workbench.restore") : t("workbench.maximize")}
            tooltip={
              <Tip
                label={workbenchIsMaximized() ? t("workbench.restore") : t("workbench.maximize")}
                shortcut="mod+shift+b"
                placement="bottom"
              />
            }
            onPress={toggleWorkbenchMaximized}
            testID="maximize-workbench"
          />
          <IconButton
            icon="close"
            label={t("workbench.closePane")}
            tooltip={<Tip label={t("workbench.closePane")} shortcut="mod+\\" placement="bottom" />}
            onPress={() => closeWorkbenchPane()}
            testID="close-workbench"
          />
        </TitleBar>
      </View>
      <If when={activeWorkbenchPane()?.kind === "changes"}>
        <Changes />
      </If>
      <If when={activeWorkbenchPane()?.kind === "files"}>
        <FilesPanel wide={wideFiles()} />
      </If>
      <If when={activeWorkbenchPane()?.kind === "chat"}>
        <SideChat />
      </If>
    </View>
  );
}
