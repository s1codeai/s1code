import { FloatingUpdate, visibleUpdateRun } from "../updates/SidebarUpdate";
import { computed, keymap, lifecycle, signal, View, type MouseEvent, type Point } from "nsh";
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
import { LaunchComposer, LaunchPage, LaunchTitle } from "../newthread/LaunchPage";
import { NewThread } from "../newthread/NewThread";
import { ComputerOff } from "../environments/LocalEnvironment";
import { localEnvironmentEnabled } from "../../store/environments";
import { SearchPalette, toggleSearch } from "../search/SearchPalette";
import { BranchPickerHost } from "../workbench/BranchPicker";
import { PullRequestThreadHost } from "../newthread/PullRequestThreadDialog";
import { SettingsView } from "../settings/SettingsView";
import { closeSettings, narrowNav, query } from "../settings/navigation";
import { Sidebar } from "../sidebar/Sidebar";
import { setSidebarWidth, SIDEBAR_MAX_WIDTH, SIDEBAR_MIN_WIDTH, sidebarCollapsed, sidebarWidth } from "../sidebar/view";
import { Conversation } from "../thread/Conversation";
import { Topbar } from "../thread/Topbar";
import { trackBrowser, floatingPane } from "../workbench/browser/state";
import { BrowserOpening, FloatingBrowser } from "../workbench/browser/FloatingBrowser";
import { Workbench } from "../workbench/Workbench";
import { currentThreadId, forgePage, selectedLaunch, startNewThreadHere, unwatchSubagent, watchSubagent } from "../../store/selection";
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
import { drawerOpen, openSettings, setDrawerOpen, settingsOpen, settingsPage } from "../../shared/dialogs";
import { closePane, newSideChatFromSelection, toggleLauncherKind } from "../workbench/actions";
import { toggleDetails, toggleThreadWorkbench } from "../workbench/tools";
import { trackContext } from "../workbench/context";
import { trackGit } from "../workbench/git";
import { trackAutoPull } from "../workbench/gitFlow";
import { trackDiffDefaults } from "../workbench/diff";
import { trackProactivePanels } from "../workbench/proactivePanels";
import { mainFeed, sideFeed } from "../../store/feed";
import { ShortcutModifier, trackShortcutModifier } from "../../ui/keys";
import { ownInput } from "../../lib/input";
import { HoverPointer } from "../../ui/InteractiveHoverCard";
import { clearResultPointer, dismissResult, trackingResultPointer } from "../../ui/Result";
import { ThreadResults } from "../thread/ThreadResults";

type Opening = { owner: string; browser: boolean };

const computerOff = () => !localEnvironmentEnabled() && catalogReady() && environments().length === 0;

function Main(props: { covered?: boolean }) {
  const hasThread = () => currentThreadId() !== null;
  const width = signal(0);
  const clearance = () => {
    if (!toolsPreference() || workbenchOpen()) return 0;
    const inset = isNarrow() ? 48 : 36;
    return Math.max(0, Math.min(inset, columnWidth + inset * 2 - width()));
  };
  return (
    <View
      testID={hasThread() ? "main" : "new-thread"}
      class={`relative h-full min-w-0 flex-1 flex-col bg-background ${readingPane}`}
      onLayout={({ bounds }) => width.set(bounds.size.width)}
    >
      <ThreadResults>
        <If when={hasThread() || !computerOff()} else={<ComputerOff />}>
          <MainTitleBar besideWorkbench>
            <If when={hasThread()} else={
              <If when={selectedLaunch()}>{(launch) => <LaunchTitle launch={launch()} width={width()} />}</If>
            }>
              <Topbar width={width()} covered={props.covered === true} />
            </If>
          </MainTitleBar>
          <If when={hasThread() || selectedLaunch() !== undefined} else={<NewThread />}>
            <View class="min-h-0 flex-1 flex-col" style={{ paddingRight: clearance() }}>
              <If when={hasThread()} else={
                <If when={selectedLaunch()}>{(launch) => <LaunchPage launch={launch()} />}</If>
              }>
                <Conversation />
              </If>
              <View
                class={`w-full shrink-0 self-center pb-3 ${composerGutter}`}
                style={{ maxWidth: columnWidth }}
              >
                <If when={hasThread()} else={
                  <If when={selectedLaunch()}>{(launch) => <LaunchComposer launch={launch()} />}</If>
                }>
                  <Composer />
                </If>
              </View>
            </View>
          </If>
        </If>
      </ThreadResults>
    </View>
  );
}

export function Shell() {
  const floatingUpdates = () => {
    if (settingsOpen()) return (settingsPage() !== "about" && settingsPage() !== "environment") || (isNarrow() && narrowNav()) || !!query();
    return welcomeVisible() || (isNarrow() ? !drawerOpen() : sidebarCollapsed());
  };
  trackSettling();
  trackPlace();
  trackGit();
  trackAutoPull();
  trackContext();
  watch(workbenchOwner, restoreWorkbenchForThread);
  trackBrowser();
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
  const tracking = () => trackingResultPointer() || pointer?.() || mainFeed.thread()?.busy || sideFeed.thread()?.busy;
  const reset = () => modifier.set(false);
  watch(lifecycle, reset);
  const move = (event: MouseEvent) => {
    clearResultPointer();
    trackShortcutModifier(modifier, event);
    pointer?.()?.(event.pagePosition);
  };
  return (
    <View testID="shell" class="flex-1 flex-row bg-background" {...ownInput}
      onTouchStart={() => { ownInput.onTouchStart(); dismissReviewConfirmationOnPointer(); dismissResult(); }}
      onMouseMove={tracking() ? move : undefined}
      onMouseLeave={(event) => { clearResultPointer(); reset(); pointer?.()?.(event.pagePosition); }}
      onFocusOut={reset}>
      <LeadingSplit
        testID="sidebar-split"
        size={sidebarWidth()}
        minSize={SIDEBAR_MIN_WIDTH}
        maxSize={SIDEBAR_MAX_WIDTH}
        label={t("sidebar.resize")}
        visible={!isNarrow() && !sidebarCollapsed()}
        onResize={setSidebarWidth}
        lead={
          <If when={!isNarrow()}>
            <View class="h-full w-full">
              <Sidebar />
            </View>
          </If>
        }
        rest={<WorkspaceContent />}
      />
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
  const wide = () => isWide() && (!width() || width() >= workbenchMinWidth + 361);
  const beside = () => workbenchOpen() && wide();
  const overlay = () => workbenchOpen() && !wide();
  const maximized = () => beside() && workbenchIsMaximized();
  const opening = computed<Opening | null>((last: Opening | null | undefined) => {
    const owner = workbenchOwner();
    if (!owner || !workbenchOpen()) return null;
    if (owner === last?.owner) return last;
    const kind = activeWorkbenchPane()?.kind;
    return { owner, browser: kind === "browser" || kind === "render" };
  });
  const full = () => isNarrow() || workbenchIsMaximized();
  return (
    <View testID="split-area" class="relative h-full min-w-0 flex-1 flex-row" onLayout={({ bounds }) => width.set(bounds.size.width)}>
      <Split
        size={workbenchWidthValue(opening()?.browser)}
        minSize={workbenchMinWidth}
        maxSize={Math.min(workbenchMaxWidth(), Math.max(workbenchMinWidth, width() - 361))}
        label={t("workbench.resize")}
        firstVisible={!maximized()}
        secondVisible={beside()}
        maximizeSecond={maximized()}
        first={<Main covered={overlay()} />}
        onResize={setWorkbenchWidth}
        second={
          <If when={beside()}>
            <View class="h-full w-full" testID="workbench-pane">
              <Workbench />
            </View>
          </If>
        }
      />
      <BrowserOpening />
      <If when={!isNarrow() ? floatingPane() : null}>{(pane) => <FloatingBrowser pane={pane()} />}</If>
      <If when={overlay()}>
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
  );
}
