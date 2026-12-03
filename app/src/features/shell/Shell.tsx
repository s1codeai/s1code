import { effect, keymap, signal, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { columnWidth, composerOverhang, isCompact, isNarrow, isWide, readingGutter } from "../../ui/layout";
import { Sheet } from "../../ui/Sheet";
import { Split } from "../../ui/Split";
import { ToastHost } from "../../ui/Toast";
import { Composer } from "../composer/Composer";
import { NewThread } from "../newthread/NewThread";
import { SearchPalette, toggleSearch } from "../search/SearchPalette";
import { SettingsView } from "../settings/SettingsView";
import { Sidebar } from "../sidebar/Sidebar";
import { sidebarCollapsed } from "../sidebar/view";
import { Conversation } from "../thread/Conversation";
import { Topbar } from "../thread/Topbar";
import { Workbench } from "../workbench/Workbench";
import { currentThreadId, source, startNewThread, unwatchSubagent, watchSubagent } from "../../store/client";
import { ConfirmHost } from "./confirm";
import { goBack, goForward, recordPlace, toggleSidebar } from "./navigation";
import {
  activeSideChat,
  activeWorkbenchPane,
  detailsInset,
  detailsOpen,
  drawerOpen,
  setMainWidth,
  openSettings,
  reopenClosedPane,
  restoreWorkbenchForThread,
  setDrawerOpen,
  setSettingsOpen,
  setWorkbenchWidth,
  settingsOpen,
  toggleDetails,
  toggleWorkbench,
  toggleWorkbenchMaximized,
  toggleWorkbenchPane,
  workbenchIsMaximized,
  workbenchMaxWidth,
  workbenchMinWidth,
  workbenchOpen,
  workbenchWidthValue,
} from "./state";
import { closePane, newSideChat, toggleLauncherKind } from "../workbench/actions";
import { DetailsCard } from "../workbench/DetailsCard";
import { trackGit } from "../workbench/git";
import { WaitingBanner } from "../workbench/WaitingBanner";

function Main() {
  const width = signal(0);
  const cardInset = () => (currentThreadId() === null ? 0 : detailsInset());
  const gutter = () => readingGutter(width() - cardInset());
  return (
    <View
      testID={currentThreadId() === null ? "new-thread" : "main"}
      class="relative h-full min-w-0 flex-1 flex-col bg-background"
      onLayout={({ bounds }) => {
        width.set(bounds.size.width);
        setMainWidth(bounds.size.width);
      }}
    >
      <If when={currentThreadId() !== null} else={<NewThread gutter={gutter()} />}>
        <Topbar />
        <If when={detailsOpen() && !workbenchOpen()}>
          <View class="absolute right-3 top-11 z-10">
            <DetailsCard />
          </View>
        </If>
        <View class="min-h-0 flex-1 flex-col" style={{ paddingRight: cardInset() }}>
          <Conversation gutter={gutter()} />
          <View
            class="w-full shrink-0 self-center pb-3"
            style={{ maxWidth: columnWidth, paddingHorizontal: gutter() - composerOverhang }}
          >
            <WaitingBanner />
            <Composer />
          </View>
        </View>
      </If>
    </View>
  );
}

export function Shell() {
  effect(recordPlace);
  trackGit();
  effect(() => restoreWorkbenchForThread(currentThreadId()));
  effect(() => {
    const target = activeSideChat();
    untracked(() => {
      if (target) watchSubagent(target.threadId, target.envId);
      else unwatchSubagent();
    });
  });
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
    "mod+alt+b": () => {
      if (currentThreadId() === null || settingsOpen()) return;
      toggleWorkbench();
    },
    "mod+shift+b": () => {
      if (currentThreadId() === null || settingsOpen()) return;
      toggleDetails();
    },
    "mod+alt+e": () => {
      if (currentThreadId() === null || settingsOpen()) return;
      toggleWorkbenchMaximized();
    },
    "mod+shift+d": () => {
      if (currentThreadId() === null || settingsOpen()) return;
      toggleWorkbenchPane("changes");
    },
    "mod+shift+f": () => {
      if (currentThreadId() === null || settingsOpen()) return;
      toggleWorkbenchPane("files");
    },
    "mod+j": () => {
      if (currentThreadId() === null || settingsOpen()) return;
      toggleLauncherKind("terminal");
    },
    "mod+shift+s": () => {
      if (currentThreadId() === null || settingsOpen()) return;
      void newSideChat();
    },
    "mod+w": () => {
      const pane = activeWorkbenchPane();
      if (settingsOpen() || !pane) return;
      void closePane(pane);
    },
    "mod+shift+t": () => {
      if (currentThreadId() === null || settingsOpen()) return;
      reopenClosedPane();
    },
  });
  return (
    <View
      class="flex-1 flex-row bg-background"
      style={{
        paddingTop: "env(safe-area-inset-top)",
        paddingBottom: "env(safe-area-inset-bottom)",
        paddingLeft: "env(safe-area-inset-left)",
        paddingRight: "env(safe-area-inset-right)",
      }}
    >
      <If when={!settingsOpen()} else={<SettingsView />}>
        <Workspace />
      </If>
      <SearchPalette />
      <ConfirmHost />
      <ToastHost />
    </View>
  );
}

function WideContent() {
  const open = () => workbenchOpen();
  const maximized = () => open() && workbenchIsMaximized();
  return (
    <View class="h-full min-w-0 flex-1 flex-row" testID="split-area">
      <Split
        size={workbenchWidthValue()}
        minSize={workbenchMinWidth}
        maxSize={workbenchMaxWidth()}
        label={t("workbench.resize")}
        firstVisible={!maximized()}
        secondVisible={open()}
        maximizeSecond={maximized()}
        first={<Main />}
        onResize={setWorkbenchWidth}
        second={
          <If when={open()}>
            <View class="h-full w-full" testID="workbench-pane">
              <Workbench />
            </View>
          </If>
        }
      />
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
      <If
        when={isWide()}
        else={
          <View class="relative h-full min-w-0 flex-1 flex-row">
            <Main />
            <If when={workbenchOpen()}>
              <View
                testID="workbench-pane"
                class="h-full shrink-0"
                classList={{
                  "absolute inset-y-0 right-0 z-20 w-[36%] min-w-[320px] max-w-[640px] border-l border-line-1": isCompact() && !workbenchIsMaximized(),
                  "absolute inset-0 z-20": isNarrow() || (isCompact() && workbenchIsMaximized()),
                }}
              >
                <Workbench />
              </View>
            </If>
          </View>
        }
      >
        <WideContent />
      </If>
      <If when={isNarrow()}>
        <Sheet open={drawerOpen()} side="left" label={t("top.openSidebar")} testID="drawer" onOpenChange={setDrawerOpen}>
          <Sidebar />
        </Sheet>
      </If>
    </View>
  );
}
