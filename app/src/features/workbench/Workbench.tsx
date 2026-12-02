import { effect, Scroll, View } from "nsh";
import { t } from "nsh/i18n";
import { currentItemIds, item, type ItemView } from "../../store/client";
import { IconButton } from "../../ui/IconButton";
import { Tab, Tabs } from "../../ui/Tabs";
import { Txt } from "../../ui/Txt";
import { closeWorkbench, openWorkbench, pinnedChild, selectedFile, selectedTool, toggleWorkbenchMaximized, workbenchIsMaximized, workbenchTab } from "../shell/state";
import { DiffBlock } from "../thread/DiffBlock";
import { FileRow } from "../thread/FileList";
import { fileChanges } from "../thread/rows";
import { ToolView } from "../thread/ToolView";
import { ContextPanel } from "./ContextPanel";
import { FilesPanel, refreshFiles } from "./FilesPanel";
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
        <View class="items-center p-6">
          <Txt tone="3">{t("workbench.noTool")}</Txt>
        </View>
      }
    >
      {(current) => (
        <View class="p-2">
          <ToolView item={current()} />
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
    if (workbenchTab() === "files") refreshFiles();
  });
  return (
    <View testID="workbench" class="h-full w-full flex-col bg-background">
      <View class="h-10 shrink-0 flex-row items-center gap-1 border-b border-line-1 px-2">
        <View class="min-w-0 flex-1 overflow-hidden">
          <Tabs label={t("workbench.sections")}>
            <Tab
              testID="tab-changes"
              icon="diff"
              label={t("chip.changes")}
              selected={workbenchTab() === "changes"}
              onPress={() => openWorkbench("changes")}
            />
            <Tab
              testID="tab-files"
              icon="folder"
              label={t("chip.files")}
              selected={workbenchTab() === "files"}
              onPress={() => openWorkbench("files")}
            />
            <Tab
              testID="tab-context"
              icon="sliders"
              label={t("chip.context")}
              selected={workbenchTab() === "context"}
              onPress={() => openWorkbench("context")}
            />
            <Tab
              testID="tab-subagents"
              icon="fork"
              label={t("chip.subagents")}
              selected={workbenchTab() === "subagents"}
              onPress={() => openWorkbench("subagents")}
            />
            <If when={pinnedChild()}>
              <Tab
                testID="tab-child"
                icon="fork"
                label={t("chip.child")}
                selected={workbenchTab() === "child"}
                onPress={() => openWorkbench("child")}
              />
            </If>
            <If when={selectedTool() !== null}>
              <Tab
                testID="tab-tools"
                icon="terminal"
                label={t("chip.tool")}
                selected={workbenchTab() === "tools"}
                onPress={() => openWorkbench("tools")}
              />
            </If>
          </Tabs>
        </View>
        <IconButton
          icon={workbenchIsMaximized() ? "sidebar" : "panel"}
          label={workbenchIsMaximized() ? t("workbench.restore") : t("workbench.maximize")}
          onPress={toggleWorkbenchMaximized}
          testID="maximize-workbench"
        />
        <IconButton icon="close" label={t("common.close")} onPress={closeWorkbench} testID="close-workbench" />
      </View>
      <Scroll class="flex-1" testID="workbench-body">
        <SurfaceBody />
      </Scroll>
    </View>
  );
}
