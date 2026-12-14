import { SidebarUpdate } from "../updates/SidebarUpdate";
import { cleanup, effect, signal, View, Scroll } from "nsh";
import { t } from "nsh/i18n";
import { allThreads, environmentOf, isOnline, LOCAL, source, threadKey } from "../../store/session";
import { currentThread, currentThreadId, forgePage } from "../../store/selection";
import { storageSize } from "../../i18n/format";
import { noteInput } from "../../lib/input";
import { worktreeDiskPressures } from "../../store/worktrees";
import { environmentName } from "../../shared/names";
import { IconButton } from "../../ui/IconButton";
import { Kbd } from "../../ui/Kbd";
import { isNarrow } from "../../ui/layout";
import { VirtualRows } from "../../ui/VirtualRows";
import { ListItem, NavRows } from "../../ui/ListItem";
import { Tip } from "../../ui/Tip";
import { openSearch } from "../search/SearchPalette";
import { SidebarHeader } from "../shell/Chrome";
import { openForgePage } from "../shell/navigation";
import { openWorktreeSettings } from "../environments/target";
import { setDrawerOpen, setSettingsOpen } from "../../shared/dialogs";
import { newChat } from "./actions";
import { SectionBody, SectionHeader } from "./SectionHeader";
import { ThreadRow } from "./ThreadRow";
import { hiddenNavigationEntries, keepOrderWhileRenaming, markSeen, passesFilter } from "./view";
import { rowsMayMove, setListOrigin } from "./shiftGuard";
import { glide, retain } from "../../ui/motion";
import { ChatsSection, WorkspaceSection } from "./WorkspaceSection";
import { shortcuts } from "../../shared/shortcuts";

const pinnedOpen = signal(true);

function Pinned() {
  const pinned = () =>
    allThreads()
      .filter((thread) => thread.pinned && passesFilter(thread))
      .sort((a, b) => (b.pinnedAt ?? 0) - (a.pinnedAt ?? 0));
  const kept = retain(keepOrderWhileRenaming(pinned), threadKey);
  const flow = glide(() => kept().map((entry) => threadKey(entry.item)).join("\n"), undefined, "snap");
  return (
    <If when={kept().length > 0}>
      <View onLayout={rowsMayMove}>
        <SectionHeader label={t("sidebar.pinned")} open={pinnedOpen()} testID="pinned-toggle" onToggle={() => pinnedOpen.set(!pinnedOpen())} />
        <SectionBody open={pinnedOpen()} flow={flow}>
          <VirtualRows each={kept()} keyExtractor={(entry) => threadKey(entry.item)} estimatedItemSize={isNarrow() ? 44 : 28} contentClass="gap-0.5">
            {(entry) => <ThreadRow thread={entry().item} leaving={entry().leaving} arriving={entry().arriving} />}
          </VirtualRows>
        </SectionBody>
      </View>
    </If>
  );
}

export function Sidebar() {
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
            selected={!forgePage() && currentThreadId() === null}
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
        <Each of={worktreeDiskPressures().filter(({ envId }) => isOnline(envId))} key={({ envId }) => envId}>
          {(entry) => <ListItem testID={entry().envId === LOCAL ? "sidebar-low-disk" : `sidebar-low-disk-${entry().envId}`} icon="alert-circle"
            label={entry().envId === LOCAL
              ? t("sidebar.lowDisk", { free: storageSize(entry().pressure.freeBytes) })
              : t("sidebar.lowDiskOn", { free: storageSize(entry().pressure.freeBytes), env: environmentName(environmentOf(entry().envId), entry().envId) })}
            onPress={() => {
              setDrawerOpen(false);
              openWorktreeSettings(entry().envId);
            }} />}
        </Each>
        <Scroll class="min-h-0 flex-1" contentClass="pt-4 pb-2" onWheel={noteInput} onScrollDragStart={noteInput} onScrollDragEnd={noteInput}>
          <View ref={setListOrigin} class="w-full gap-4">
            <Pinned />
            <WorkspaceSection />
            <ChatsSection />
          </View>
        </Scroll>
        <View class="min-h-7 flex-row items-center justify-between">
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
          <SidebarUpdate closeDrawer={() => setDrawerOpen(false)} />
        </View>
      </View>
    </NavRows.Provider>
  );
}
