import { View } from "nsh";
import { t } from "nsh/i18n";
import { isCompact, isNarrow, isWide } from "../../ui/layout";
import { Sheet } from "../../ui/Sheet";
import { ToastHost } from "../../ui/Toast";
import { ApprovalsDialog } from "../approvals/ApprovalsDialog";
import { Composer } from "../composer/Composer";
import { NewThread } from "../newthread/NewThread";
import { SettingsDialog } from "../settings/SettingsDialog";
import { Sidebar } from "../sidebar/Sidebar";
import { Conversation } from "../thread/Conversation";
import { Topbar } from "../thread/Topbar";
import { Workbench } from "../workbench/Workbench";
import { currentThreadId } from "../../store/client";
import { drawerOpen, setDrawerOpen, workbenchTab } from "./state";

function Main() {
  return (
    <If when={currentThreadId() !== null} else={<NewThread />}>
      <View testID="main" class="h-full min-w-0 flex-1 flex-col bg-background">
        <Topbar />
        <Conversation />
        <View class="shrink-0 pb-2.5" classList={{ "px-[22px]": isWide(), "px-4": isCompact(), "px-3": isNarrow() }}>
          <Composer />
        </View>
      </View>
    </If>
  );
}

export function Shell() {
  return (
    <View testID="shell" class="flex-1 flex-row bg-background">
      <If when={!isNarrow()}>
        <View class="h-full shrink-0" classList={{ "w-[240px]": isWide(), "w-[204px]": isCompact() }}>
          <Sidebar />
        </View>
      </If>
      <View class="h-full min-w-0 flex-1 flex-row">
        <Main />
        <If when={workbenchTab() !== null && isWide()}>
          <View class="h-full min-w-0 flex-[0.92] border-l border-line-1">
            <Workbench />
          </View>
        </If>
        <If when={workbenchTab() !== null && !isWide()}>
          <View class="absolute inset-0 z-20">
            <Workbench />
          </View>
        </If>
      </View>
      <If when={isNarrow()}>
        <Sheet open={drawerOpen()} side="left" label={t("top.openSidebar")} testID="drawer" onOpenChange={setDrawerOpen}>
          <Sidebar />
        </Sheet>
      </If>
      <ApprovalsDialog />
      <SettingsDialog />
      <ToastHost />
    </View>
  );
}
