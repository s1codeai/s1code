import { effect, Scroll, View } from "nsh";
import { t } from "nsh/i18n";
import { currentItemIds, currentThreadId, item, type ItemView } from "../../store/client";
import { IconButton } from "../../ui/IconButton";
import { isNarrow, isWide } from "../../ui/layout";
import { Pressable } from "../../ui/Pressable";
import { Tab, Tabs } from "../../ui/Tabs";
import { TitleBar } from "../../ui/TitleBar";
import { Txt } from "../../ui/Txt";
import { SidebarHeader } from "../shell/Chrome";
import {
  chooseWorkbenchTab,
  closeToolInWorkbench,
  closeWorkbench,
  pinnedChild,
  selectedFile,
  selectedTool,
  toggleWorkbenchMaximized,
  unpinChild,
  workbenchIsMaximized,
  workbenchTab,
} from "../shell/state";
import { sidebarCollapsed } from "../sidebar/view";
import { DiffBlock } from "../thread/DiffBlock";
import { FileRow } from "../thread/FileList";
import { fileChanges } from "../thread/rows";
import { ToolView } from "../thread/ToolView";
import { ContextPanel } from "./ContextPanel";
import { FilesPanel, refreshFiles, resetFiles } from "./FilesPanel";
import { PinnedChild, SubagentsPanel } from "./SubagentsPanel";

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
    <If
      when={files().length > 0}
      else={
        <View class="items-center p-6">
          <Txt tone="3">{t("workbench.noChanges")}</Txt>
        </View>
      }
    >
      <View class="border-b border-line-1 p-1.5">
        <Each of={files()} key={(file) => file.path}>
          {(file) => <FileRow file={file()} />}
        </Each>
      </View>
      <DiffBlock hunks={hunks()} testID="workbench-diff" />
    </If>
  );
}

function ToolDetails() {
  const value = () => {
    const id = selectedTool();
    return id ? item(id) : undefined;
  };
  return (
    <If
      when={value()}
      else={
        <View class="items-center gap-2 p-6">
          <Txt tone="3">{t("workbench.noTool")}</Txt>
          <If when={selectedTool() !== null}>
            <Pressable shape="inline" label={t("common.close")} testID="close-tool" onPress={closeToolInWorkbench}>
              <Txt size="small" tone="3" hoverTone="1">
                {t("common.close")}
              </Txt>
            </Pressable>
          </If>
        </View>
      }
    >
      {(current) => (
        <View class="w-full gap-1.5 p-2">
          <View class="flex-row items-center justify-end">
            <IconButton icon="close" size={24} iconSize={14} label={t("common.close")} testID="close-tool" onPress={closeToolInWorkbench} />
          </View>
          <ToolView item={current()} inWorkbench />
        </View>
      )}
    </If>
  );
}

function SurfaceBody() {
  return (
    <View class="w-full">
      <If when={workbenchTab() === "subagents"}>
        <SubagentsPanel />
      </If>
      <If when={workbenchTab() === "files"}>
        <FilesPanel />
      </If>
      <If when={workbenchTab() === "context"}>
        <ContextPanel />
      </If>
      <If when={workbenchTab() === "tools"}>
        <ToolDetails />
      </If>
      <If when={workbenchTab() === "child"}>
        <PinnedChild />
      </If>
      <If when={workbenchTab() === "changes"}>
        <Changes />
      </If>
    </View>
  );
}

export function Workbench() {
  effect(() => {
    const threadId = currentThreadId();
    if (workbenchTab() === "files") refreshFiles();
    else resetFiles(threadId);
  });
  effect(() => {
    if (workbenchTab() === "child" && !pinnedChild()) unpinChild();
  });
  const showControls = () => !isNarrow() && sidebarCollapsed() && (!isWide() || workbenchIsMaximized());
  return (
    <View testID="workbench" class="h-full w-full flex-col bg-background">
      <View class="shrink-0 flex-row border-b border-line-1">
        <If when={showControls()}>
          <SidebarHeader />
        </If>
        <View class="min-w-0 flex-1">
          <TitleBar>
            <Scroll horizontal scrollbar={false} class="h-full min-w-0 flex-1" contentClass="h-full flex-row items-center">
              <Tabs label={t("workbench.sections")}>
                <Tab
                  testID="tab-changes"
                  icon="diff"
                  label={t("chip.changes")}
                  selected={workbenchTab() === "changes"}
                  onPress={() => chooseWorkbenchTab("changes")}
                />
                <Tab
                  testID="tab-files"
                  icon="folder"
                  label={t("chip.files")}
                  selected={workbenchTab() === "files"}
                  onPress={() => chooseWorkbenchTab("files")}
                />
                <Tab
                  testID="tab-context"
                  icon="sliders"
                  label={t("chip.context")}
                  selected={workbenchTab() === "context"}
                  onPress={() => chooseWorkbenchTab("context")}
                />
                <Tab
                  testID="tab-subagents"
                  icon="fork"
                  label={t("chip.subagents")}
                  selected={workbenchTab() === "subagents"}
                  onPress={() => chooseWorkbenchTab("subagents")}
                />
                <If when={pinnedChild()}>
                  <Tab
                    testID="tab-child"
                    icon="fork"
                    label={t("chip.child")}
                    selected={workbenchTab() === "child"}
                    onPress={() => chooseWorkbenchTab("child")}
                  />
                </If>
                <If when={selectedTool() !== null}>
                  <Tab
                    testID="tab-tools"
                    icon="terminal"
                    label={t("chip.tool")}
                    selected={workbenchTab() === "tools"}
                    onPress={() => chooseWorkbenchTab("tools")}
                  />
                </If>
              </Tabs>
            </Scroll>
            <If when={isWide()}>
              <IconButton
                icon={workbenchIsMaximized() ? "sidebar" : "panel"}
                label={workbenchIsMaximized() ? t("workbench.restore") : t("workbench.maximize")}
                onPress={toggleWorkbenchMaximized}
                testID="maximize-workbench"
              />
            </If>
            <IconButton icon="close" label={t("common.close")} onPress={closeWorkbench} testID="close-workbench" />
          </TitleBar>
        </View>
      </View>
      <Scroll class="flex-1" testID="workbench-body">
        <SurfaceBody />
      </Scroll>
    </View>
  );
}
