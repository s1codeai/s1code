import { Scroll, View } from "nsh";
import { t } from "nsh/i18n";
import { currentItemIds, currentThreadId, item, threads, type ItemView } from "../../store/client";
import { IconButton } from "../../ui/IconButton";
import { Tab, Tabs } from "../../ui/Tabs";
import { TitleBar } from "../../ui/TitleBar";
import { Txt } from "../../ui/Txt";
import { closeWorkbench, openWorkbench, selectedFile, workbenchTab } from "../shell/state";
import { DiffBlock } from "../thread/DiffBlock";
import { FileRow } from "../thread/FileList";
import { SubagentRow } from "../thread/Subagents";
import { fileChanges, isDelegation } from "../thread/rows";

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

function Subagents() {
  const values = () => currentItemIds().map((id) => item(id)).filter((value): value is ItemView => isDelegation(value));
  const children = () => {
    const shown = new Set(values().map((value) => value.childThreadId));
    return threads().filter((thread) => !!thread.parentThreadId && thread.parentThreadId === currentThreadId() && !shown.has(thread.threadId));
  };
  return (
    <If when={values().length || children().length} else={
      <View class="items-center p-6"><Txt tone="3">{t("workbench.noSubagents")}</Txt></View>
    }>
      <View class="px-3 py-1.5">
        <Each of={values()} key={(value) => value.itemId}>
          {(value) => <SubagentRow value={value()} onNavigate={closeWorkbench} />}
        </Each>
        <Each of={children()} key={(child) => child.threadId}>
          {(child) => <SubagentRow thread={child()} onNavigate={closeWorkbench} />}
        </Each>
      </View>
    </If>
  );
}

export function Workbench() {
  return (
    <View testID="workbench" class="h-full w-full flex-col bg-background">
      <View class="shrink-0 border-b border-line-1">
        <TitleBar>
          <Tabs label={t("workbench.sections")}>
            <Tab
              testID="tab-changes"
              icon="diff"
              label={t("chip.changes")}
              selected={workbenchTab() === "changes"}
              onPress={() => openWorkbench("changes")}
            />
            <Tab
              testID="tab-subagents"
              icon="fork"
              label={t("chip.subagents")}
              selected={workbenchTab() === "subagents"}
              onPress={() => openWorkbench("subagents")}
            />
          </Tabs>
          <View class="flex-1" />
          <IconButton icon="close" label={t("common.close")} onPress={closeWorkbench} testID="close-workbench" />
        </TitleBar>
      </View>
      <Scroll class="flex-1">
        <If when={workbenchTab() === "changes"} else={<Subagents />}>
          <Changes />
        </If>
      </Scroll>
    </View>
  );
}
