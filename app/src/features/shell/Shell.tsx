import { UpdateDialogHost } from "../updates/dialog";
import { UpdateResults, visibleUpdateRun } from "../updates/SidebarUpdate";
import { keymap, signal, View, type Point } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { trackSettling } from "./settling";
import { shortcuts } from "../../shared/shortcuts";
import { columnWidth, composerGutter, isCompact, isNarrow, isWide, readingPane } from "../../ui/layout";
import { Sheet } from "../../ui/Sheet";
import { LeadingSplit, Split } from "../../ui/Split";
import { ToastHost } from "../../ui/Toast";
import { ForgeListPage } from "../forge/ForgeListPage";
import { Composer } from "../composer/Composer";
import { createPickerPanel, MainPickerPanel } from "../composer/ModelPicker";
import { NewThread } from "../newthread/NewThread";
import { ComputerOff } from "../environments/LocalEnvironment";
import { localEnvironmentEnabled } from "../../store/environments";
import { SearchPalette, toggleSearch } from "../search/SearchPalette";
import { BranchPickerHost } from "../workbench/BranchPicker";
import { PullRequestThreadHost } from "../newthread/PullRequestThreadDialog";
import { SettingsView } from "../settings/SettingsView";
import { closeSettings } from "../settings/navigation";
import { Sidebar } from "../sidebar/Sidebar";
import { setSidebarWidth, SIDEBAR_MAX_WIDTH, SIDEBAR_MIN_WIDTH, sidebarCollapsed, sidebarWidth } from "../sidebar/view";
import { Conversation } from "../thread/Conversation";
import { Topbar } from "../thread/Topbar";
import { Workbench } from "../workbench/Workbench";
import { currentThreadId, forgePage, startNewThreadHere, unwatchSubagent, watchSubagent } from "../../store/selection";
import { catalogReady, environments, localOnline, source } from "../../store/session";
import { ConfirmHost } from "../../shared/confirm";
import { PullRequestDialogHost } from "../thread/PullRequests";
import { IssueDialogHost } from "../thread/Issues";
import { FolderPromptHost } from "../newthread/FolderPrompt";
import { PairDialogHost } from "../environments/PairDialog";
import { AccountDialog, SignInDialog } from "../environments/Account";
import { ConnectSetupDialog } from "../environments/ConnectSetup";
import { RenameDialog } from "../environments/RenameDialog";
import { trackFirstRun, WelcomePage, welcomeVisible } from "../welcome/Welcome";
import { DeviceApprovalHost } from "../environments/DeviceApprovals";
import { refreshAccount } from "../environments/accountState";
import { ProjectPromptHost } from "../newthread/ProjectPrompt";
import { goBack, goForward, toggleSidebar, trackPlace } from "./navigation";
import {
  activeSideChat,
  activeWorkbenchPane,
  reopenClosedPane,
  restoreWorkbenchForThread,
  workbenchOwner,
  toggleWorkbench,
  toggleWorkbenchMaximized,
  toggleWorkbenchPane,
  workbenchIsMaximized,
  workbenchOpen,
} from "../../shared/panes";
import { detailsOpen, setWorkbenchWidth, toggleDetails, workbenchMaxWidth, workbenchMinWidth, workbenchWidthValue } from "../../shared/layout";
import { drawerOpen, openSettings, setDrawerOpen, settingsOpen } from "../../shared/dialogs";
import { closePane, newSideChatFromSelection, toggleLauncherKind } from "../workbench/actions";
import { DetailsCard } from "../workbench/DetailsCard";
import { trackContext } from "../workbench/context";
import { trackGit } from "../workbench/git";
import { trackAutoPull } from "../workbench/gitFlow";
import { trackDiffDefaults } from "../workbench/diff";
import { trackProactivePanels } from "../workbench/proactivePanels";
import { WaitingBanner } from "../workbench/WaitingBanner";
import { BackgroundWorkLine } from "../thread/BackgroundWork";
import { ownInput } from "../../lib/input";
import { HoverPointer } from "../../ui/InteractiveHoverCard";

const DETAILS_TOP = 44;
const DETAILS_BOTTOM = 12;

const computerOff = () => !localEnvironmentEnabled() && catalogReady() && environments().length === 0;

function Main() {
  const height = signal(0);
  return (
    <View
      testID={currentThreadId() === null ? "new-thread" : "main"}
      class={`relative h-full min-w-0 flex-1 flex-col bg-background ${readingPane}`}
      onLayout={({ bounds }) => height.set(bounds.size.height)}
    >
      <If when={currentThreadId() !== null} else={<If when={computerOff()} else={<NewThread />}><ComputerOff /></If>}>
        <Topbar />
        <View class="min-h-0 flex-1 flex-col">
          <Conversation />
          <View class={`w-full shrink-0 self-center pb-3 ${composerGutter}`} style={{ maxWidth: columnWidth }}>
            <WaitingBanner />
            <BackgroundWorkLine />
            <Composer />
          </View>
        </View>
        <If when={detailsOpen()}>
          <View class="absolute right-3 top-11 z-10">
            <DetailsCard maxHeight={height() - DETAILS_TOP - DETAILS_BOTTOM} />
          </View>
        </If>
      </If>
    </View>
  );
}

export function Shell() {
  const floatingUpdates = () => settingsOpen() || welcomeVisible() || (isNarrow() ? !drawerOpen() : sidebarCollapsed());
  trackSettling();
  trackPlace();
  trackGit();
  trackAutoPull();
  trackContext();
  watch(workbenchOwner, restoreWorkbenchForThread);
  trackFirstRun();
  watch(() => localOnline() || (catalogReady() && !localEnvironmentEnabled()), (ready) => {
    if (ready) void refreshAccount();
  });
  trackDiffDefaults();
  trackProactivePanels();
  watch(activeSideChat, (target) => {
    if (target) watchSubagent(target.threadId, target.envId);
    else unwatchSubagent();
  });
  const inThread = (run: () => void) => () => {
    if (currentThreadId() !== null && !settingsOpen() && !forgePage()) run();
  };
  keymap.bind({
    [shortcuts.back]: goBack,
    [shortcuts.forward]: goForward,
    [shortcuts.toggleSidebar]: toggleSidebar,
    [shortcuts.search]: toggleSearch,
    [shortcuts.newChat]: () => {
      if (source() === "pending") return;
      setDrawerOpen(false);
      closeSettings();
      startNewThreadHere();
    },
    [shortcuts.settings]: () => {
      setDrawerOpen(false);
      openSettings();
    },
    [shortcuts.workbench]: inThread(toggleWorkbench),
    [shortcuts.details]: inThread(toggleDetails),
    [shortcuts.maximize]: inThread(toggleWorkbenchMaximized),
    [shortcuts.changes]: inThread(() => toggleWorkbenchPane("changes")),
    [shortcuts.files]: inThread(() => toggleWorkbenchPane("files")),
    [shortcuts.terminal]: inThread(() => toggleLauncherKind("terminal")),
    [shortcuts.sideChat]: inThread(newSideChatFromSelection),
    [shortcuts.closePane]: () => {
      const pane = activeWorkbenchPane();
      if (settingsOpen() || forgePage() || !pane) return;
      void closePane(pane);
    },
    [shortcuts.reopenPane]: inThread(reopenClosedPane),
  });
  return (
    <View
      class="flex-1 flex-row bg-background antialiased"
      style={{
        paddingTop: "env(safe-area-inset-top)",
        paddingBottom: "env(safe-area-inset-bottom)",
        paddingLeft: "env(safe-area-inset-left)",
        paddingRight: "env(safe-area-inset-right)",
      }}
    >
      <If when={!settingsOpen()} else={<SettingsView />}>
        <If when={welcomeVisible()} else={<Workspace />}>
          <WelcomePage />
        </If>
      </If>
      <SearchPalette />
      <UpdateDialogHost />
      <UpdateResults floating={floatingUpdates()} />
      <BranchPickerHost />
      <PullRequestThreadHost />
      <PullRequestDialogHost />
      <IssueDialogHost />
      <FolderPromptHost />
      <PairDialogHost />
      <SignInDialog />
      <AccountDialog />
      <ConnectSetupDialog />
      <RenameDialog />
      <DeviceApprovalHost />
      <ProjectPromptHost />
      <ConfirmHost />
      <ToastHost clearFooter={!floatingUpdates() && Boolean(visibleUpdateRun())} />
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
  const picker = createPickerPanel();
  const pointer = signal<((point: Point) => void) | null>(null);
  watch(currentThreadId, () => picker.set(null));
  watch(forgePage, () => picker.set(null));
  return <MainPickerPanel.Provider value={picker}>
    <HoverPointer.Provider value={pointer}><WorkspaceLayout /></HoverPointer.Provider>
  </MainPickerPanel.Provider>;
}

function WorkspaceLayout() {
  const pointer = HoverPointer();
  const move = ({ pagePosition }: { pagePosition: Point }) => pointer?.()?.(pagePosition);
  return (
    <View testID="shell" class="flex-1 flex-row bg-background" {...ownInput}
      onMouseMove={pointer?.() ? move : undefined} onMouseLeave={pointer?.() ? move : undefined}>
      <If when={!isNarrow()} else={<WorkspaceContent />}>
        <LeadingSplit
          testID="sidebar-split"
          size={sidebarWidth()}
          minSize={SIDEBAR_MIN_WIDTH}
          maxSize={SIDEBAR_MAX_WIDTH}
          label={t("sidebar.resize")}
          visible={!sidebarCollapsed()}
          onResize={setSidebarWidth}
          lead={
            <View class="h-full w-full">
              <Sidebar />
            </View>
          }
          rest={<WorkspaceContent />}
        />
      </If>
      <If when={isNarrow()}>
        <Sheet open={drawerOpen()} side="left" label={t("top.openSidebar")} testID="drawer" onOpenChange={setDrawerOpen}>
          <Sidebar />
        </Sheet>
      </If>
    </View>
  );
}

function WorkspaceContent() {
  return <If when={forgePage()} else={<Content />}>
    {(page) => <Each of={[page()]} key={(kind) => kind}>{(kind) => <ForgeListPage kind={kind()} />}</Each>}
  </If>;
}

function Content() {
  return (
    <View class="h-full min-w-0 flex-1 flex-row">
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
    </View>
  );
}
