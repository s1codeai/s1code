import { UpdateDialogHost } from "../updates/dialog";
import { FloatingUpdate, visibleUpdateRun } from "../updates/SidebarUpdate";
import { keymap, lifecycle, signal, View, type MouseEvent, type Point } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { trackSettling } from "./settling";
import { shortcuts } from "../../shared/shortcuts";
import { columnWidth, composerGutter, isNarrow, isWide, readingPane } from "../../ui/layout";
import { Sheet } from "../../ui/Sheet";
import { LeadingSplit, Split } from "../../ui/Split";
import { ToastHost } from "../../ui/Toast";
import { dismissReviewConfirmationOnPointer } from "../forge/confirmation";
import { ReviewPage } from "../forge/ReviewPage";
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
import { MainTitleBar } from "./Chrome";
import { goBack, goForward, toggleSidebar, trackPlace } from "./navigation";
import {
  activeSideChat,
  activeWorkbenchPane,
  reopenClosedPane,
  restoreWorkbenchForThread,
  workbenchOwner,
  toggleWorkbenchMaximized,
  toggleWorkbenchPane,
  workbenchIsMaximized,
  workbenchOpen,
} from "../../shared/panes";
import { dismissTools, toolsPreference, setWorkbenchWidth, workbenchMaxWidth, workbenchMinWidth, workbenchWidthValue } from "../../shared/layout";
import { drawerOpen, openSettings, setDrawerOpen, settingsOpen } from "../../shared/dialogs";
import { closePane, newSideChatFromSelection, toggleLauncherKind } from "../workbench/actions";
import { toggleDetails, toggleThreadWorkbench } from "../workbench/tools";
import { trackContext } from "../workbench/context";
import { trackGit } from "../workbench/git";
import { trackAutoPull } from "../workbench/gitFlow";
import { trackDiffDefaults } from "../workbench/diff";
import { trackProactivePanels } from "../workbench/proactivePanels";
import { WaitingBanner } from "../workbench/WaitingBanner";
import { BackgroundWorkLine } from "../thread/BackgroundWork";
import { mainFeed, sideFeed } from "../../store/feed";
import { ShortcutModifier, trackShortcutModifier } from "../../ui/keys";
import { ownInput } from "../../lib/input";
import { HoverPointer } from "../../ui/InteractiveHoverCard";

const computerOff = () => !localEnvironmentEnabled() && catalogReady() && environments().length === 0;

function Main(props: { covered?: boolean }) {
  const hasThread = () => currentThreadId() !== null;
  const width = signal(0);
  const height = signal(0);
  const composerHeight = signal(0);
  const clearance = () => {
    if (!toolsPreference() || workbenchOpen()) return 0;
    const inset = isNarrow() ? 48 : 36;
    return Math.max(0, Math.min(inset, columnWidth + inset * 2 - width()));
  };
  return (
    <View
      testID={hasThread() ? "main" : "new-thread"}
      class={`relative h-full min-w-0 flex-1 flex-col bg-background ${readingPane}`}
      onLayout={({ bounds }) => {
        width.set(bounds.size.width);
        height.set(bounds.size.height);
      }}
    >
      <If when={hasThread() || !computerOff()} else={<ComputerOff />}>
        <MainTitleBar besideWorkbench>
          <If when={hasThread()}>
            <Topbar width={width()} availableHeight={height() - composerHeight()} covered={props.covered === true} />
          </If>
        </MainTitleBar>
        <If when={hasThread()} else={<NewThread />}>
          <View class="min-h-0 flex-1 flex-col" style={{ paddingRight: clearance() }}>
            <Conversation />
            <View
              class={`w-full shrink-0 self-center pb-3 ${composerGutter}`}
              onLayout={({ bounds }) => composerHeight.set(bounds.size.height)}
              style={{ maxWidth: columnWidth }}
            >
              <WaitingBanner />
              <BackgroundWorkLine />
              <Composer />
            </View>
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
  watch(() => settingsOpen() || !!forgePage() || drawerOpen(), (covered) => {
    if (covered) dismissTools();
  });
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
    [shortcuts.workbench]: inThread(toggleThreadWorkbench),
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
  }, { overFocused: true });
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
      <FloatingUpdate shown={floatingUpdates()} />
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

function WideContent(props: { width: number }) {
  const open = () => workbenchOpen();
  const maximized = () => open() && workbenchIsMaximized();
  return (
    <View class="h-full min-w-0 flex-1 flex-row" testID="split-area">
      <Split
        size={workbenchWidthValue()}
        minSize={workbenchMinWidth}
        maxSize={Math.min(workbenchMaxWidth(), Math.max(workbenchMinWidth, props.width - 361))}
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
  const modifier = signal(false);
  watch(currentThreadId, () => picker.set(null));
  watch(forgePage, () => picker.set(null));
  return <MainPickerPanel.Provider value={picker}>
    <HoverPointer.Provider value={pointer}>
      <ShortcutModifier.Provider value={modifier}><WorkspaceLayout /></ShortcutModifier.Provider>
    </HoverPointer.Provider>
  </MainPickerPanel.Provider>;
}

function WorkspaceLayout() {
  const pointer = HoverPointer();
  const modifier = ShortcutModifier();
  const tracking = () => pointer?.() || mainFeed.thread()?.busy || sideFeed.thread()?.busy;
  const reset = () => modifier.set(false);
  watch(lifecycle, reset);
  const move = (event: MouseEvent) => {
    trackShortcutModifier(modifier, event);
    pointer?.()?.(event.pagePosition);
  };
  return (
    <View testID="shell" class="flex-1 flex-row bg-background" {...ownInput}
      onTouchStart={() => { ownInput.onTouchStart(); dismissReviewConfirmationOnPointer(); }}
      onMouseMove={tracking() ? move : undefined}
      onMouseLeave={(event) => { reset(); pointer?.()?.(event.pagePosition); }}
      onFocusOut={reset}>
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
    {(page) => <ReviewPage kind={page()} />}
  </If>;
}

function Content() {
  const width = signal(0);
  const full = () => isNarrow() || workbenchIsMaximized();
  return (
    <View class="h-full min-w-0 flex-1 flex-row" onLayout={({ bounds }) => width.set(bounds.size.width)}>
      <If
        when={isWide() && (!width() || width() >= workbenchMinWidth + 361)}
        else={
          <View class="relative h-full min-w-0 flex-1 flex-row">
            <Main covered={workbenchOpen()} />
            <If when={workbenchOpen()}>
              <View
                testID="workbench-pane"
                class="h-full shrink-0"
                classList={{
                  "absolute inset-y-0 right-0 z-20 w-[36%] min-w-[320px] max-w-[640px] border-l border-line-1": !full(),
                  "absolute inset-0 z-20": full(),
                }}
              >
                <Workbench overlay />
              </View>
            </If>
          </View>
        }
      >
        <WideContent width={width()} />
      </If>
    </View>
  );
}
