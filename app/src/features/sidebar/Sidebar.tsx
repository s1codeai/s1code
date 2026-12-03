import { effect, signal, View, Scroll } from "nsh";
import { t } from "nsh/i18n";
import { allThreads, approvals, currentThread, currentThreadId, source } from "../../store/client";
import { Kbd } from "../../ui/Kbd";
import { ListItem } from "../../ui/ListItem";
import { Txt } from "../../ui/Txt";
import { openSearch } from "../search/SearchPalette";
import { setDrawerOpen, setInboxOpen, setSettingsOpen } from "../shell/state";
import { SidebarHeader } from "../shell/Chrome";
import { newChat } from "./actions";
import { SectionHeader } from "./SectionHeader";
import { ThreadRow } from "./ThreadRow";
import { markSeen, passesFilter } from "./view";
import { WorkspaceSection } from "./WorkspaceSection";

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
      <View class="gap-1 pt-2">
        <ListItem
          testID="nav-new"
          tall
          icon="compose"
          label={t("nav.newChat")}
          selected={currentThreadId() === null}
          disabled={source() === "pending"}
          hint={<Kbd keys="mod+n" />}
          onPress={() => newChat()}
        />
        <ListItem
          testID="nav-search"
          tall
          icon="search"
          label={t("nav.search")}
          hint={<Kbd keys="mod+k" />}
          onPress={() => {
            setDrawerOpen(false);
            openSearch();
          }}
        />
        <ListItem
          testID="nav-inbox"
          tall
          icon="shield"
          label={t("inbox.title")}
          trailing={
            <If when={approvals().length > 0}>
              <Txt size="small" tone="warning" tabular testID="inbox-count">
                {String(approvals().length)}
              </Txt>
            </If>
          }
          onPress={() => {
            setDrawerOpen(false);
            setInboxOpen(true);
          }}
        />
      </View>
      <Scroll class="min-h-0 flex-1" contentClass="gap-4 pt-4 pb-2">
        <Pinned />
        <WorkspaceSection />
      </Scroll>
      <ListItem
        testID="nav-settings"
        tall
        icon="sliders"
        label={t("nav.settings")}
        hint={<Kbd keys="mod+," />}
        onPress={() => {
          setDrawerOpen(false);
          setSettingsOpen(true);
        }}
      />
    </View>
  );
}
