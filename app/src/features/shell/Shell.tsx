import { effect, keymap, View } from "nsh";
import { t } from "nsh/i18n";
import { composerGutter, isCompact, isNarrow, isWide } from "../../ui/layout";
import { Sheet } from "../../ui/Sheet";
import { Dialog } from "../../ui/Dialog";
import { Split } from "../../ui/Split";
import { ToastHost } from "../../ui/Toast";
import { Composer } from "../composer/Composer";
import { InboxPanel } from "../inbox/InboxPanel";
import { NewThread } from "../newthread/NewThread";
import { SearchPalette, toggleSearch } from "../search/SearchPalette";
import { SettingsView } from "../settings/SettingsView";
import { Sidebar } from "../sidebar/Sidebar";
import { sidebarCollapsed } from "../sidebar/view";
import { Conversation } from "../thread/Conversation";
import { Topbar } from "../thread/Topbar";
import { Workbench } from "../workbench/Workbench";
import { currentThreadId, source, startNewThread } from "../../store/client";
import { ConfirmHost } from "./confirm";
import { goBack, goForward, recordPlace, toggleSidebar } from "./navigation";
import {
  cycleWorkbenchLayout,
  drawerOpen,
  inboxIsOpen,
  openSettings,
  restoreWorkbenchForThread,
  setDrawerOpen,
  setInboxOpen,
  setSettingsOpen,
  setWorkbenchWidth,
  settingsOpen,
  workbenchIsMaximized,
  workbenchMaxWidth,
  workbenchMinWidth,
  workbenchTab,
  workbenchWidthValue,
} from "./state";

function Main() {
  return (
    <If when={currentThreadId() !== null} else={<NewThread />}>
      <View testID="main" class="h-full min-w-0 flex-1 flex-col bg-background">
        <Topbar />
        <Conversation />
        <View class="shrink-0 pb-1.5" style={{ paddingHorizontal: composerGutter() }}>
          <Composer />
        </View>
      </View>
    </If>
  );
}

export function Shell() {
  effect(recordPlace);
  effect(() => restoreWorkbenchForThread(currentThreadId()));
  keymap.bind({
    "mod+[": goBack,
    "mod+]": goForward,
    "mod+b": toggleSidebar,
    "mod+k": toggleSearch,
    "mod+n": () => {
      if (source() === "pending") return;
      setDrawerOpen(false);
      setSettingsOpen(false);
      startNewThread();
    },
    "mod+,": () => {
      setDrawerOpen(false);
      openSettings();
    },
    "mod+shift+b": cycleWorkbenchLayout,
  });
  return (
    <View class="flex-1 flex-row bg-background">
      <If when={!settingsOpen()} else={<SettingsView />}>
        <Workspace />
      </If>
      <Dialog
        open={inboxIsOpen()}
        title={t("inbox.title")}
        closeLabel={t("common.close")}
        wide
        testID="inbox-dialog"
        onOpenChange={setInboxOpen}
      >
        <View class="h-[420px] w-full">
          <InboxPanel />
        </View>
      </Dialog>
      <SearchPalette />
      <ConfirmHost />
      <ToastHost />
    </View>
  );
}

function Workspace() {
  return (
    <View testID="shell" class="flex-1 flex-row bg-background">
      <If when={!isNarrow() && !sidebarCollapsed()}>
        <View class="h-full shrink-0" classList={{ "w-[260px]": isWide(), "w-[220px]": isCompact() }}>
          <Sidebar />
        </View>
      </If>
      <View class="h-full min-w-0 flex-1 flex-row">
        <SplitArea />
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
    </View>
  );
}

function SplitArea() {
  return (
    <If when={workbenchTab() !== null && isWide() && !workbenchIsMaximized()} else={<WorkbenchColumn />}>
      <View class="h-full min-w-0 flex-1 flex-row" testID="split-area">
        <Split
          size={workbenchWidthValue()}
          minSize={workbenchMinWidth}
          maxSize={workbenchMaxWidth}
          label={t("workbench.resize")}
          first={<Main />}
          onResize={setWorkbenchWidth}
          second={
            <View class="h-full w-full border-l border-line-1" testID="workbench-pane">
              <Workbench />
            </View>
          }
        />
      </View>
    </If>
  );
}

function WorkbenchColumn() {
  const maximized = () => workbenchIsMaximized();
  return (
    <View class="h-full min-w-0 flex-1 flex-row" testID="split-area">
      <If when={!maximized()}>
        <Main />
      </If>
      <If when={workbenchTab() !== null && isWide()}>
        <View
          testID="workbench-pane"
          class="h-full border-l border-line-1"
          classList={{ "min-w-0 flex-1": maximized(), "shrink-0": !maximized() }}
          style={maximized() ? { flexGrow: 1 } : { width: workbenchWidthValue() }}
        >
          <Workbench />
        </View>
      </If>
    </View>
  );
}
