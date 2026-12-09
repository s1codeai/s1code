import { SidebarUpdate, SidebarVersionNotice } from "../updates/SidebarUpdate";
import { effect, signal, View, Scroll } from "nsh";
import { t } from "nsh/i18n";
import { allThreads, environmentOf, isOnline, LOCAL, source } from "../../store/session";
import { currentThread, currentThreadId } from "../../store/selection";
import { storageSize } from "../../i18n/format";
import { worktreeDiskPressures } from "../../store/worktrees";
import { environmentName } from "../../shared/names";
import { setSettingsTarget } from "../environments/target";
import { IconButton } from "../../ui/IconButton";
import { Kbd } from "../../ui/Kbd";
import { ListItem } from "../../ui/ListItem";
import { Tip } from "../../ui/Tip";
import { openSearch } from "../search/SearchPalette";
import { SidebarHeader } from "../shell/Chrome";
import { focusWorktreeSettings, setDrawerOpen, setSettingsOpen } from "../../shared/dialogs";
import { newChat } from "./actions";
import { SectionHeader } from "./SectionHeader";
import { ThreadRow } from "./ThreadRow";
import { markSeen, passesFilter } from "./view";
import { ChatsSection, WorkspaceSection } from "./WorkspaceSection";
import { shortcuts } from "../../shared/shortcuts";

const pinnedOpen = signal(true);

function Pinned() {
  const pinned = () =>
    allThreads()
      .filter((thread) => thread.pinned && passesFilter(thread))
      .sort((a, b) => (b.pinnedAt ?? 0) - (a.pinnedAt ?? 0));
  return (
    <If when={pinned().length > 0}>
      <View class="gap-1">
        <SectionHeader label={t("sidebar.pinned")} open={pinnedOpen()} testID="pinned-toggle" onToggle={() => pinnedOpen.set(!pinnedOpen())} />
        <If when={pinnedOpen()}>
          <Each of={pinned()} key={(thread) => thread.threadId}>
            {(thread) => <ThreadRow thread={thread()} />}
          </Each>
        </If>
      </View>
    </If>
  );
}

export function Sidebar() {
  effect(() => {
    const current = currentThread();
    if (current) markSeen(current);
  });
  return (
    <View testID="sidebar" class="h-full w-full flex-col bg-sidebar px-2 pb-3">
      <SidebarHeader />
      <View class="gap-0.5 pt-2">
        <ListItem
          testID="nav-new"
          icon="new-chat"
          label={t("nav.newChat")}
          selected={currentThreadId() === null}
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
      </View>
      <Each of={worktreeDiskPressures().filter(({ envId }) => isOnline(envId))} key={({ envId }) => envId}>
        {(entry) => <ListItem testID={entry().envId === LOCAL ? "sidebar-low-disk" : `sidebar-low-disk-${entry().envId}`} icon="alert-circle"
          label={entry().envId === LOCAL
            ? t("sidebar.lowDisk", { free: storageSize(entry().pressure.freeBytes) })
            : t("sidebar.lowDiskOn", { free: storageSize(entry().pressure.freeBytes), env: environmentName(environmentOf(entry().envId), entry().envId) })}
          onPress={() => {
            setDrawerOpen(false);
            setSettingsTarget(entry().envId);
            focusWorktreeSettings();
          }} />}
      </Each>
      <Scroll class="min-h-0 flex-1" contentClass="gap-4 pt-4 pb-2">
        <Pinned />
        <ChatsSection />
        <WorkspaceSection />
      </Scroll>
      <SidebarVersionNotice closeDrawer={() => setDrawerOpen(false)} />
      <View class="min-h-7 flex-row items-center gap-1">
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
        <View class="min-w-0 flex-1 flex-row justify-end">
          <SidebarUpdate closeDrawer={() => setDrawerOpen(false)} />
        </View>
      </View>
    </View>
  );
}
