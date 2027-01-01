import { FloatingUpdate } from "../updates/SidebarUpdate";
import { WhatsNewHost } from "../updates/Updated";
import { computed, keymap, lifecycle, signal, View, type MouseEvent, type Point } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { trackSettling } from "./settling";
import { trackDone } from "./done";
import { shortcuts } from "../../shared/shortcuts";
import { chatColumn } from "../../ui/appearance";
import { composerGutter, isNarrow, readingPane } from "../../ui/layout";
import { NoticeHost } from "../../ui/TopNotice";
import { Sheet } from "../../ui/Sheet";
import { pillBarHeight, titleBarHeight } from "../../ui/TitleBar";
import { LeadingSplit, Split } from "../../ui/Split";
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
import { setSidebarWidth, SIDEBAR_MAX_WIDTH, SIDEBAR_MIN_WIDTH, sidebarCollapsed, sidebarWidth, trackNow } from "../sidebar/view";
import { Conversation } from "../thread/Conversation";
import { Topbar } from "../thread/Topbar";
import { livePages, trackBrowser } from "../workbench/browser/state";
import { BrowserPages } from "../workbench/browser/BrowserPanel";
import { ToolsVeil } from "../workbench/DetailsCard";
import { Workbench } from "../workbench/Workbench";
import { displayOf } from "../workstream/chat/display";
import { GoalLine } from "../workstream/chat/Goal";
import { NewWorkstreamHost } from "../workstream/NewWorkstream";
import { shownProject, trackProjectPage } from "../workstream/page";
import { ProjectSide } from "../workstream/ProjectPane";
import { ProjectViewerHost } from "../workstream/ProjectViewer";
import { WorkstreamDialogHost } from "../workstream/WorkstreamDialogs";
import { TaskPageHost } from "../workstream/TaskPage";
import { workingChat } from "../workstream/taskView";
import { WorkstreamPill } from "../workstream/WorkstreamPill";
import { currentThreadId, forgePage, selectedLaunch, startNewThreadHere, unwatchSubagent, watchSubagent } from "../../store/selection";
import { catalogReady, environments, localOnline, source } from "../../store/session";
import { panelSlide, type PanelSlide } from "./panelSlide";
import { ConfirmHost } from "../../shared/confirm";
import { PullRequestDialogHost } from "../thread/PullRequests";
import { IssueDialogHost } from "../thread/Issues";
import { HandoffDialogHost } from "../thread/HandoffDialog";
import { trackMoves } from "../environments/linkedView";
import { LinkedThreadHost } from "../environments/LinkedConversation";
import { SshVerificationHost } from "../environments/SshVerification";
import { AddMachineHost } from "../environments/add/AddMachineDialog";
import { AccountDialog, SignInDialog } from "../environments/Account";
import { RenameDialog } from "../environments/RenameDialog";
import { ImportPage } from "../welcome/ImportPage";
import { importing, importVisit } from "../welcome/importVisit";
import { StorageFailed, storageFailed } from "../welcome/StorageFailed";
import { trackFirstRun, WelcomeLayer, welcomeShown, welcomeVisible } from "../welcome/Welcome";
import { DeviceApprovalHost } from "../environments/DeviceApprovals";
import { refreshAccount } from "../environments/accountState";
import { AddProjectHost } from "../newthread/AddProject";
import { MainTitleBar } from "./Chrome";
import { chatSide, toggleSide } from "./side";
import { goBack, goForward, toggleSidebar, trackPlace, trackRemovedMachines } from "./navigation";
import {
  activeSideChat,
  activeWorkbenchPane,
  reopenClosedPane,
  restoreWorkbenchForThread,
  workbenchOwner,
  toggleWorkbenchMaximized,
  toggleWorkbenchPane,
  workbenchOpen,
} from "../../shared/panes";
import { besideWorkbench, setWorkbenchWidth, splitFits, splitWidth, toolPanel, toolsCovering, workbenchMaxWidth, workbenchMinWidth, workbenchWidthValue, type WorkbenchRoom } from "../../shared/layout";
import { drawerOpen, openSettings, setDrawerOpen, settingsOpen, settingsPage } from "../../shared/dialogs";
import { closePane, newSideChatFromSelection, toggleLauncherKind } from "../workbench/actions";
import { toggleDetails, toolsClearance } from "../workbench/tools";
import { trackContext } from "../workbench/context";
import { trackGit } from "../workbench/git";
import { trackAutoPull } from "../workbench/gitFlow";
import { trackProactivePanels } from "../workbench/proactivePanels";
import { mainFeed, sideFeed } from "../../store/feed";
import { ShortcutModifier, trackShortcutModifier } from "../../ui/keys";
import { ownInput } from "../../lib/input";
import { HoverPointer } from "../../ui/InteractiveHoverCard";
import { clearResultPointer, trackingResultPointer } from "../../ui/Result";
import { VideoStills } from "../../ui/VideoStill";
import { ThreadResults } from "../thread/ThreadResults";

const PILL_DROP = 16;

type Opening = { owner: string; browser: boolean };

const computerOff = () => !localEnvironmentEnabled() && catalogReady() && environments().length === 0;

function Main(props: { slide: PanelSlide }) {
  const hasThread = () => currentThreadId() !== null;
  const width = signal(0);
  const room = signal(0);
  const clearance = () => toolsClearance(width());
  const project = shownProject;
  return (
    <View
      testID={hasThread() ? "main" : "new-thread"}
      class={`relative h-full min-w-0 flex-1 flex-col bg-background ${readingPane}`}
      onLayout={({ bounds }) => width.set(bounds.size.width)}
    >
      <NoticeHost />
      <ThreadResults hidden={chatSide().covers}>
        <If when={hasThread() || !computerOff()} else={<ComputerOff />}>
          <View class="shrink-0" classList={{ "absolute inset-x-0 top-0 z-20": !!project() }}>
            <MainTitleBar besideWorkbench>
              <If when={hasThread()} else={
                <If when={selectedLaunch()}>{(launch) => <LaunchTitle launch={launch()} width={width()} />}</If>
              }>
                <If when={!project()}><Topbar width={width()} room={room()} /></If>
              </If>
            </MainTitleBar>
            <If when={project()}>
              {(thread) => (
                <View class="absolute inset-x-0 top-0 items-center justify-center px-12 pointer-events-box-none" style={{ height: pillBarHeight(), ...props.slide.centre }}>
                  <WorkstreamPill thread={thread()} />
                </View>
              )}
            </If>
          </View>
          <If when={hasThread() || selectedLaunch() !== undefined} else={<NewThread />}>
            <View class="min-h-0 flex-1 flex-col">
              <View class="relative min-h-0 flex-1 flex-col" onLayout={({ bounds }) => room.set(bounds.size.height)}>
                <If when={hasThread()} else={
                  <If when={selectedLaunch()}>{(launch) => <LaunchPage launch={launch()} inset={clearance()} />}</If>
                }>
                  <Conversation display={displayOf(project())} inset={clearance()} topInset={project() ? titleBarHeight() + PILL_DROP : undefined} shift={props.slide.column}
                    head={<If when={project()?.workstream?.goal}>{(goal) => <GoalLine goal={goal()} />}</If>} />
                </If>
                <ToolsVeil active={hasThread()} width={width()} />
                <If when={project()}>{(thread) => <TaskPageHost project={thread()} />}</If>
              </View>
              <View class="w-full shrink-0 pointer-events-box-none" style={{ paddingRight: clearance() }}>
              <View
                class={`w-full shrink-0 self-center pb-3 ${composerGutter}`}
                style={{ maxWidth: chatColumn(), ...props.slide.column }}
              >
                <If when={hasThread()} else={
                  <If when={selectedLaunch()}>{(launch) => <LaunchComposer launch={launch()} />}</If>
                }>
                  <Composer />
                </If>
              </View>
              </View>
            </View>
          </If>
        </If>
      </ThreadResults>
    </View>
  );
}

export function Shell() {
  const settingUp = () => welcomeVisible() || storageFailed() || importVisit() !== null;
  const covered = computed(() => settingsOpen() || settingUp());
  const sidebarHidden = () => covered() || (isNarrow() ? !drawerOpen() : sidebarCollapsed());
  const floatingUpdates = () => {
    if (settingsOpen()) return (settingsPage() !== "about" && settingsPage() !== "machines") || (isNarrow() && narrowNav()) || !!query();
    return sidebarHidden();
  };
  trackMoves();
  trackSettling();
  trackPlace();
  trackRemovedMachines();
  trackDone();
  trackNow();
  trackGit();
  trackAutoPull();
  trackContext();
  trackProjectPage();
  watch(workbenchOwner, restoreWorkbenchForThread);
  watch(workbenchOpen, () => toolsCovering.set(false));
  trackBrowser();
  watch(() => settingsOpen() || !!forgePage() || drawerOpen(), (covered) => {
    if (covered) toolPanel.set(null);
  });
  trackFirstRun();
  watch(() => localOnline() || (catalogReady() && !localEnvironmentEnabled()), (ready) => {
    if (ready) void refreshAccount();
  });
  trackProactivePanels();
  watch(computed(() => activeSideChat() ?? workingChat()), (target) => {
    if (target) watchSubagent(target.threadId, target.envId);
    else unwatchSubagent();
  });
  keymap.bind({
    [shortcuts.back]: () => { if (!settingUp()) goBack(); },
    [shortcuts.forward]: () => { if (!settingUp()) goForward(); },
    [shortcuts.toggleSidebar]: () => { if (!settingUp()) toggleSidebar(); },
    [shortcuts.search]: () => { if (!settingUp()) toggleSearch(); },
    [shortcuts.newChat]: () => {
      if (source() === "pending" || settingUp()) return;
      setDrawerOpen(false);
      closeSettings();
      startNewThreadHere();
    },
    [shortcuts.settings]: () => {
      if (importing()) return;
      setDrawerOpen(false);
      openSettings();
    },
  });
  const inThread = computed(() => currentThreadId() !== null && !covered() && !forgePage());
  watch(inThread, active => active ? keymap.bind({
    [shortcuts.workbench]: toggleSide,
    [shortcuts.details]: toggleDetails,
    [shortcuts.maximize]: toggleWorkbenchMaximized,
    [shortcuts.changes]: () => toggleWorkbenchPane("changes"),
    [shortcuts.files]: () => toggleWorkbenchPane("files"),
    [shortcuts.terminal]: () => toggleLauncherKind("terminal"),
    [shortcuts.sideChat]: newSideChatFromSelection,
    [shortcuts.closePane]: () => {
      const pane = activeWorkbenchPane();
      if (pane) void closePane(pane);
    },
    [shortcuts.reopenPane]: reopenClosedPane,
  }, { overFocused: true }) : undefined);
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
      <If when={settingsOpen()}><SettingsView /></If>
      <If when={!settingsOpen() && storageFailed()}><StorageFailed /></If>
      <If when={!settingsOpen() ? importVisit() : null}>{(visit) => <ImportPage visit={visit()} />}</If>
      <Workspace covered={covered()} />
      <VideoStills />
      <If when={!settingsOpen() && welcomeShown()}><WelcomeLayer /></If>
      <SearchPalette />
      <FloatingUpdate shown={!settingUp() && floatingUpdates()} sidebarHidden={sidebarHidden()} />
      <WhatsNewHost />
      <BranchPickerHost />
      <PullRequestThreadHost />
      <PullRequestDialogHost />
      <IssueDialogHost />
      <AddMachineHost />
      <SshVerificationHost />
      <HandoffDialogHost />
      <LinkedThreadHost />
      <SignInDialog />
      <AccountDialog />
      <RenameDialog />
      <DeviceApprovalHost />
      <AddProjectHost />
      <NewWorkstreamHost />
      <WorkstreamDialogHost />
      <ProjectViewerHost />
      <ConfirmHost />
    </View>
  );
}

function Workspace(props: { covered: boolean }) {
  const picker = createPickerPanel();
  const pointer = signal<((point: Point) => void) | null>(null);
  const modifier = signal(false);
  watch(currentThreadId, () => picker.set(null));
  watch(forgePage, () => picker.set(null));
  watch(() => props.covered, () => {
    picker.set(null);
    modifier.set(false);
  });
  return <MainPickerPanel.Provider value={picker}>
    <HoverPointer.Provider value={pointer}>
      <ShortcutModifier.Provider value={modifier}><WorkspaceLayout covered={props.covered} /></ShortcutModifier.Provider>
    </HoverPointer.Provider>
  </MainPickerPanel.Provider>;
}

function WorkspaceLayout(props: { covered: boolean }) {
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
    <View testID="shell" class="flex-1 flex-row bg-background" classList={{ hidden: props.covered }} {...ownInput}
      onTouchStart={() => { ownInput.onTouchStart(); dismissReviewConfirmationOnPointer(); }}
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
          <If when={!isNarrow() && !props.covered}>
            <View class="h-full w-full">
              <Sidebar />
            </View>
          </If>
        }
        rest={<WorkspaceContent covered={props.covered} />}
      />
      <If when={isNarrow() && !props.covered}>
        <Sheet open={drawerOpen()} side="left" label={t("top.openSidebar")} testID="drawer" onOpenChange={setDrawerOpen}>
          <Sidebar />
        </Sheet>
      </If>
    </View>
  );
}

function WorkspaceContent(props: { covered: boolean }) {
  return <>
    <If when={props.covered ? null : forgePage()}>{(page) => <ReviewPage scope={page()} />}</If>
    <Content covered={props.covered || !!forgePage()} />
  </>;
}

function Content(props: { covered: boolean }) {
  const side = computed(chatSide);
  const pages = livePages();
  const opening = computed<Opening | null>((last: Opening | null | undefined) => {
    const { owner, open, room } = side();
    if (!owner || !open) return null;
    return owner === last?.owner ? last : { owner, browser: room === "browser" };
  });
  const room = computed((): WorkbenchRoom => {
    if (side().room === "project") return "project";
    return opening()?.browser ? "browser" : "tools";
  });
  const widest = () => Math.min(workbenchMaxWidth(), Math.max(workbenchMinWidth, besideWorkbench()));
  const width = () => Math.min(workbenchWidthValue(room()), widest());
  const slide = panelSlide({
    open: () => side().open,
    owner: () => `${side().owner}\n${splitFits()}`,
    slides: () => !side().overlay && side().room === "project",
    width,
    room: splitWidth,
  });
  const shown = () => side().open || slide.leaving();
  return (
    <View testID="split-area" class="relative h-full min-w-0 flex-1 flex-row" classList={{ hidden: props.covered }}
      onLayout={({ bounds }) => { if (!props.covered) splitWidth.set(bounds.size.width); }}>
      <Split
        size={workbenchWidthValue(room())}
        minSize={workbenchMinWidth}
        maxSize={widest()}
        label={t("workbench.resize")}
        firstVisible={!side().maximized}
        secondVisible={shown()}
        leavingSecond={slide.leaving() ? width() : undefined}
        overlaySecond={side().overlay}
        maximizeSecond={side().maximized}
        sliding={slide.sliding()}
        first={<If when={!props.covered}><View class="h-full w-full flex-row"><Main slide={slide} /></View></If>}
        onResize={(width) => setWorkbenchWidth(width, room())}
        second={
          <If when={shown() || pages().length > 0}>
            <View class="relative h-full w-full flex-col" style={slide.panel} classList={{ "border-l border-line-1": side().overlay === "edge", "-ml-px border-l border-line-1 bg-background": slide.sliding() }} testID="workbench-pane">
              <If when={shown() && !props.covered}>
                <If when={shownProject()} else={<Workbench />}>{(project) => <ProjectSide project={project()} />}</If>
              </If>
              <BrowserPages pages={pages()} covered={props.covered} />
            </View>
          </If>
        }
      />
      <If when={!props.covered && (side().maximized || side().overlay === "full")}><NoticeHost /></If>
    </View>
  );
}
