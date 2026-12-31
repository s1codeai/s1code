import { SidebarUpdate } from "../updates/SidebarUpdate";
import { UpdatedStrip } from "../updates/Updated";
import { cleanup, lifecycle, signal, View, Scroll } from "nsh";
import { t } from "nsh/i18n";
import { allThreads, source, threadKey } from "../../store/session";
import { composedKey, currentThread, forgePage } from "../../store/selection";
import type { ThreadView } from "../../store/types";
import { noteInput } from "../../lib/input";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { ControlRow } from "../../ui/ControlRow";
import { IconButton } from "../../ui/IconButton";
import { Kbd } from "../../ui/Kbd";
import { isNarrow } from "../../ui/layout";
import { VirtualRows } from "../../ui/VirtualRows";
import { ListItem, NavRows } from "../../ui/ListItem";
import { Tip } from "../../ui/Tip";
import { openSearch } from "../search/SearchPalette";
import { SidebarHeader } from "../shell/Chrome";
import { selectedDraft } from "../newthread/drafts";
import { openForgePage } from "../shell/navigation";
import { setDrawerOpen, setSettingsOpen } from "../../shared/dialogs";
import { newChat } from "./actions";
import { HostPressureButton } from "./HostPressure";
import { SectionBody, SectionHeader, threadRows, type ThreadEntry } from "./SectionHeader";
import { ThreadRow } from "./ThreadRow";
import { hiddenNavigationEntries, keepOrderWhileRenaming, markSeen, passesFilter, rowKey, sidebarNow, sortThreads, workstreamPlace } from "./view";
import { rowsMayMove, setListOrigin } from "./shiftGuard";
import { rowMotion } from "../../ui/motion";
import { ChatsSection, ProjectSection, strayUnsent, UnsentRow, WorkspaceSection } from "./WorkspaceSection";
import { DoneSection } from "./DoneSection";
import { doneSink } from "./doneSink";
import { shortcuts } from "../../shared/shortcuts";
import { scrollbarTheme } from "../../ui/scrollbar";
import { scrollEdges } from "../../ui/scrollEdges";

const pinnedOpen = signal(true);

function PinnedRow(props: { entry: ThreadEntry<ThreadView> }) {
  const motion = rowMotion(() => props.entry.arriving);
  return <ThreadRow thread={props.entry.item} motion={motion} />;
}

function Pinned() {
  const pinned = () => sortThreads(allThreads().filter((thread) => thread.pinned && passesFilter(thread)), "pinned");
  const { rows, flow } = threadRows(keepOrderWhileRenaming(pinned), threadKey);
  return (
    <If when={rows().length > 0}>
      <View onLayout={rowsMayMove}>
        <SectionHeader label={t("sidebar.pinned")} open={pinnedOpen()} count={rows().length} testID="pinned-toggle" onToggle={() => pinnedOpen.set(!pinnedOpen())} />
        <SectionBody open={pinnedOpen()} count={rows().length} flow={flow}>
          <VirtualRows each={rows()} keyExtractor={(entry) => threadKey(entry.item)} estimatedItemSize={isNarrow() ? 44 : 28} contentClass="gap-0.5">
            {(entry) => <PinnedRow entry={entry()} />}
          </VirtualRows>
        </SectionBody>
      </View>
    </If>
  );
}

const LIST_FADE = 40;

export function Sidebar() {
  const edges = scrollEdges("vertical", LIST_FADE);
  const sink = doneSink();
  const clock = pending();
  const tick = () => sidebarNow.set(Date.now());
  watch(lifecycle, (phase) => {
    if (phase === "background") return;
    tick();
    clock.every(15_000, tick);
    return clock.cancel;
  });
  cleanup(() => setListOrigin(null));
  watch(currentThread, (current) => {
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
            selected={composedKey() !== null && !selectedDraft()}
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
              selected={forgePage() !== null} onPress={() => openForgePage(forgePage() ?? "all")} />
          </If>
        </View>
        <Scroll testID="sidebar-scroll" ref={sink.list} scrollbar={scrollbarTheme} smoothWheel bounces={edges.limit() > 0} class="-mx-2 min-h-0 flex-1"
          fadingEdgeLength={sink.fade(edges.fade(), edges.size())} onLayout={edges.view} onScroll={sink.scrolled} onWheel={noteInput} onScrollDragStart={noteInput} onScrollDragEnd={noteInput}>
          <View ref={(view) => { setListOrigin(view); sink.content(view); }} onLayout={edges.content} class="w-full justify-between gap-4 px-2 pt-4 pb-2" style={{ minHeight: Math.floor(edges.size()) }}>
            <View class="w-full gap-4" classList={{ "pointer-events-none": sink.moving() }} style={sink.lift()}>
              <If when={strayUnsent().length > 0}>
                <View class="w-full gap-0.5">
                  <Each of={strayUnsent()} key={rowKey}>{(row) => <UnsentRow row={row()} />}</Each>
                </View>
              </If>
              <Pinned />
              <If when={workstreamPlace() === "section"}><ProjectSection /></If>
              <WorkspaceSection />
              <ChatsSection />
            </View>
            <DoneSection sink={sink} />
          </View>
        </Scroll>
        <View class="min-h-7 flex-row items-center gap-1.5">
          <ControlRow height={28} place="navLead">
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
          </ControlRow>
          <View class="@container min-w-0 flex-1 flex-row items-center justify-end gap-1.5">
            <UpdatedStrip />
            <SidebarUpdate />
          </View>
        </View>
      </View>
    </NavRows.Provider>
  );
}
