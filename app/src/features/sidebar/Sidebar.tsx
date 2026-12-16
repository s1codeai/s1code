import { SidebarUpdate } from "../updates/SidebarUpdate";
import { cleanup, effect, lifecycle, signal, View, Scroll } from "nsh";
import { t } from "nsh/i18n";
import { allThreads, source, threadKey } from "../../store/session";
import { currentThread, currentThreadId, forgePage, selectedLaunch } from "../../store/selection";
import type { ThreadView } from "../../store/types";
import { noteInput } from "../../lib/input";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { IconButton } from "../../ui/IconButton";
import { Kbd } from "../../ui/Kbd";
import { isNarrow } from "../../ui/layout";
import { VirtualRows } from "../../ui/VirtualRows";
import { ListItem, NavRows } from "../../ui/ListItem";
import { Tip } from "../../ui/Tip";
import { openSearch } from "../search/SearchPalette";
import { SidebarHeader } from "../shell/Chrome";
import { openForgePage } from "../shell/navigation";
import { setDrawerOpen, setSettingsOpen } from "../../shared/dialogs";
import { newChat } from "./actions";
import { HostPressureButton } from "./HostPressure";
import { LaunchRow } from "./LaunchRow";
import { SectionBody, SectionHeader } from "./SectionHeader";
import { ThreadRow } from "./ThreadRow";
import { hiddenNavigationEntries, keepOrderWhileRenaming, markSeen, passesFilter, sidebarNow, sortThreads } from "./view";
import { rowsMayMove, setListOrigin } from "./shiftGuard";
import { glide, retain, rowMotion, type Kept } from "../../ui/motion";
import { ChatsSection, strayLaunches, WorkspaceSection } from "./WorkspaceSection";
import { shortcuts } from "../../shared/shortcuts";

const pinnedOpen = signal(true);

function PinnedRow(props: { entry: Kept<ThreadView> }) {
  const motion = rowMotion(() => props.entry);
  return <ThreadRow thread={props.entry.item} motion={motion} leaving={props.entry.leaving} />;
}

function Pinned() {
  const pinned = () => sortThreads(allThreads().filter((thread) => thread.pinned && passesFilter(thread)), "pinned");
  const kept = retain(keepOrderWhileRenaming(pinned), threadKey);
  const flow = glide(() => kept().map((entry) => threadKey(entry.item)).join("\n"), undefined, "snap");
  return (
    <If when={kept().length > 0}>
      <View onLayout={rowsMayMove}>
        <SectionHeader label={t("sidebar.pinned")} open={pinnedOpen()} testID="pinned-toggle" onToggle={() => pinnedOpen.set(!pinnedOpen())} />
        <SectionBody open={pinnedOpen()} flow={flow}>
          <VirtualRows each={kept()} keyExtractor={(entry) => threadKey(entry.item)} estimatedItemSize={isNarrow() ? 44 : 28} contentClass="gap-0.5">
            {(entry) => <PinnedRow entry={entry()} />}
          </VirtualRows>
        </SectionBody>
      </View>
    </If>
  );
}

export function Sidebar() {
  const clock = pending();
  const tick = () => sidebarNow.set(Date.now());
  watch(lifecycle, (phase) => {
    if (phase === "background") return;
    tick();
    clock.every(15_000, tick);
    return clock.cancel;
  });
  cleanup(() => setListOrigin(null));
  effect(() => {
    const current = currentThread();
    if (current) markSeen(current);
  });
  return (
    <NavRows.Provider value={true}>
      <View testID="sidebar" class="h-full w-full flex-col bg-sidebar px-2 pb-3">
        <SidebarHeader />
        <View class="gap-0.5 pt-2">
          <ListItem
            testID="nav-new"
            icon="new-chat"
            label={t("nav.newChat")}
            selected={!forgePage() && !selectedLaunch() && currentThreadId() === null}
            disabled={source() === "pending"}
            hint={<Kbd keys={shortcuts.newChat} />}
            onPress={() => newChat()}
          />
          <ListItem
            testID="nav-search"
            icon="search"
            label={t("nav.search")}
            hint={<Kbd keys={shortcuts.search} />}
            onPress={() => {
              setDrawerOpen(false);
              openSearch();
            }}
          />
          <If when={!hiddenNavigationEntries().includes("review")}>
            <ListItem testID="nav-review" icon="check-circle" label={t("nav.review")}
              selected={forgePage() !== null} onPress={() => openForgePage(forgePage() ?? "pullRequests")} />
          </If>
        </View>
        <Scroll class="min-h-0 flex-1" contentClass="pt-4 pb-2" onWheel={noteInput} onScrollDragStart={noteInput} onScrollDragEnd={noteInput}>
          <View ref={setListOrigin} class="w-full gap-4">
            <If when={strayLaunches().length > 0}>
              <View class="w-full gap-0.5">
                <Each of={strayLaunches()} key={(launch) => launch.id}>{(launch) => <LaunchRow launch={launch()} />}</Each>
              </View>
            </If>
            <Pinned />
            <WorkspaceSection />
            <ChatsSection />
          </View>
        </Scroll>
        <View class="min-h-7 flex-row items-center justify-between">
          <View class="flex-row items-center gap-0.5">
            <IconButton
              testID="nav-settings"
              icon="settings"
              label={t("nav.settings")}
              tooltip={<Tip label={t("nav.settings")} shortcut={shortcuts.settings} placement="top" />}
              onPress={() => {
                setDrawerOpen(false);
                setSettingsOpen(true);
              }}
            />
            <HostPressureButton />
          </View>
          <SidebarUpdate closeDrawer={() => setDrawerOpen(false)} />
        </View>
      </View>
    </NavRows.Provider>
  );
}
