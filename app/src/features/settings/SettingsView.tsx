import { sidebarWidth } from "../sidebar/view";
import { cleanup, computed, keymap, Scroll, signal, windowSize, type InputRef, type ListRef, View, type JSX, type KeyEvent, type ScrollRef, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { listKeys, moveInList, revealAndFocus } from "../../lib/input";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { Button } from "../../ui/Button";
import { dialogShown } from "../../ui/Dialog";
import { SidebarHeader } from "../shell/Chrome";
import type { IconName } from "../../ui/icons";
import { IconButton } from "../../ui/IconButton";
import { isCompact, isNarrow, settingsColumnWidth } from "../../ui/layout";
import { ListItem, NavRows } from "../../ui/ListItem";
import { SearchField } from "../../ui/TextField";
import { SettingCard, SettingRow, SettingsHeader } from "../../ui/Setting";
import { TitleBar } from "../../ui/TitleBar";
import { scrollEdges } from "../../ui/scrollEdges";
import { VirtualRows } from "../../ui/VirtualRows";
import { Txt } from "../../ui/Txt";
import { shortcuts } from "../../shared/shortcuts";
import { settingsPage, settingsSubpage, usageSettingsFocus, type SettingsPage } from "../../shared/dialogs";
import { AboutPage, aboutRows } from "./pages/About";
import { AgentsPage, agentsRows } from "./pages/Agents";
import { AppearancePage, appearanceRows } from "./pages/Appearance";
import { ArchivePage, archiveRows } from "./pages/Archive";
import { BrowserPage, browserSettingsPage, browserSettingsRows } from "./pages/Browser";
import { ChatPage, chatRows } from "./pages/Chat";
import { DiffsPage, diffSettingsPage, diffSettingsRows } from "./pages/Diffs";
import { GeneralPage, generalRows } from "./pages/General";
import { GitPage, gitRows, gitSettingsPage } from "./pages/Git";
import { MachinesPage, machinesRows } from "./pages/Machines";
import { PermissionsPage, permissionRows } from "./pages/Permissions";
import { ProjectsPage, projectsRows } from "./pages/Projects";
import { ShortcutsPage, shortcutsRows } from "./pages/Shortcuts";
import { UsagePage, usageRows } from "./pages/Usage";
import { WorktreesPage, worktreeRows } from "./pages/Worktrees";
import { providerUpdateCount } from "../updates/SettingsUpdates";
import {
  backToSettingsNav,
  closeSettings,
  focusOnRequest,
  initialFocusIndex,
  leaveSubpage,
  narrowNav,
  openSetting,
  openSettingEntry,
  settingsHeightChanged,
  query,
  returnFocus,
  searchCursor,
  targetRow,
  updateSearch,
} from "./navigation";
import { settingText, type SettingEntry, type SettingsLocale } from "./rows";
import { scrollbarTheme } from "../../ui/scrollbar";
import { NoticeHost } from "../../ui/TopNotice";

type Group = "app" | "agents" | "code" | "connections" | "more";

type Section = {
  page: SettingsPage;
  group: Group;
  icon: IconName;
  label: (locale?: SettingsLocale) => string;
  rows: () => SettingEntry[];
  view: () => JSX.Element;
};

const groupLabels: Record<Group, (() => string) | null> = {
  app: null,
  agents: () => t("settings.nav.agents"),
  code: () => t("settings.nav.code"),
  connections: () => t("settings.group.connections"),
  more: null,
};

const sections: Section[] = [
  { page: "general", group: "app", icon: "preferences", label: settingText("settings.page.general").label, rows: generalRows, view: () => <GeneralPage /> },
  { page: "appearance", group: "app", icon: "appearance", label: settingText("settings.page.appearance").label, rows: appearanceRows, view: () => <AppearancePage /> },
  { page: "chat", group: "app", icon: "chat", label: settingText("settings.page.chat").label, rows: chatRows, view: () => <ChatPage /> },
  { page: "archive", group: "app", icon: "history", label: settingText("settings.page.archive").label, rows: archiveRows, view: () => <ArchivePage /> },
  { page: "shortcuts", group: "app", icon: "keyboard", label: settingText("settings.page.shortcuts").label, rows: shortcutsRows, view: () => <ShortcutsPage /> },
  { page: "agents", group: "agents", icon: "agent", label: settingText("settings.page.agents").label, rows: agentsRows, view: () => <AgentsPage /> },
  { page: "permissions", group: "agents", icon: "shield", label: settingText("settings.page.permissions").label, rows: permissionRows, view: () => <PermissionsPage /> },
  { page: "browser", group: "agents", icon: "web", label: browserSettingsPage.label, rows: browserSettingsRows, view: () => <BrowserPage /> },
  { page: "usage", group: "agents", icon: "usage", label: settingText("settings.page.usage").label, rows: usageRows, view: () => <UsagePage /> },
  { page: "projects", group: "code", icon: "folder", label: settingText("settings.page.projects").label, rows: projectsRows, view: () => <ProjectsPage /> },
  { page: "git", group: "code", icon: "branch", label: gitSettingsPage.label, rows: gitRows, view: () => <GitPage /> },
  { page: "diffs", group: "code", icon: "diff", label: diffSettingsPage.label, rows: diffSettingsRows, view: () => <DiffsPage /> },
  { page: "worktrees", group: "code", icon: "worktree", label: settingText("settings.page.worktrees").label, rows: worktreeRows, view: () => <WorktreesPage /> },
  { page: "machines", group: "connections", icon: "laptop", label: settingText("settings.page.machines").label, rows: machinesRows, view: () => <MachinesPage /> },
  { page: "about", group: "more", icon: "info", label: settingText("settings.page.about").label, rows: aboutRows, view: () => <AboutPage /> },
];

const groupStarts = new Map(sections.flatMap((section, index) => (
  index > 0 && sections[index - 1]?.group !== section.group ? [[section.page, section.group] as const] : []
)));

const searching = () => query().trim().length > 0;
const resultID = (row: SettingEntry) => `settings-result-${row.id}`;
const normalize = (text: string) => text.normalize("NFKC").toLowerCase().trim().replace(/\s+/g, " ");

function rankOf(titles: string[], needle: string): number {
  if (titles.includes(needle)) return 0;
  if (titles.some((title) => title.startsWith(needle))) return 1;
  return titles.some((title) => title.includes(needle)) ? 2 : 3;
}

function searchEntries() {
  return sections.flatMap((section) => {
    const locales = ["en", "zh-CN"] as const;
    const labels = locales.map((locale) => normalize(section.label(locale)));
    return section.rows().map((row) => {
      const titles = locales.map((locale) => normalize(row.label(locale)));
      const terms = locales.flatMap((locale) => row.terms(locale)).map(normalize);
      const fields = [...titles, ...labels, ...terms, normalize(row.context ?? ""), normalize(row.id)];
      return { section, row, titles, fields };
    });
  });
}

const entries = computed(searchEntries);
const results = computed(() => {
  if (!searching()) return [];
  const needle = normalize(query());
  const words = needle.split(" ");
  const matches = entries().filter(({ fields }) => words.every((word) => fields.some((field) => field.includes(word))))
    .map(({ section, row, titles, fields }) => ({
      section, row, rank: rankOf(titles, needle), phrase: fields.some((field) => field.includes(needle)),
    }))
    .sort((a, b) => a.rank - b.rank);
  return words.length > 1 && matches[0]?.rank === 0 ? matches.filter((match) => match.phrase) : matches;
});

const selectedIndex = computed(() => {
  const items = results();
  const id = searchCursor() ?? returnFocus();
  if (!items.length) return -1;
  return Math.max(0, id ? items.findIndex(({ row }) => resultID(row) === id) : 0);
});

function stepResult(move: -1 | 1) {
  const rows = results();
  if (!rows.length) return;
  const next = rows[(selectedIndex() + move + rows.length) % rows.length];
  if (next) searchCursor.set(resultID(next.row));
}

function Search(props: { field: (ref: InputRef) => void }) {
  let input: InputRef | undefined;
  const clear = () => {
    updateSearch("");
    input?.focus();
  };
  const focused = signal(false);
  const composing = signal(false);
  const capture = computed(() => focused() && !composing() && Boolean(query()));
  watch(capture, (active) => active ? keymap.bind({
    arrowdown: () => stepResult(1),
    arrowup: () => stepResult(-1),
    escape: () => updateSearch(""),
  }, { when: "always", forFocus: true, repeat: true }) : undefined);
  const submit = () => {
    if (composing()) return;
    const selected = results()[selectedIndex()];
    if (selected) openSettingEntry(selected.section.page, selected.row, resultID(selected.row));
  };
  return (
    <View class="mb-2.5 flex-row">
      <SearchField inputRef={(field) => { input = field; props.field(field); }} testID="settings-search" value={query()} placeholder={t("settings.search")}
        onChange={updateSearch} onSubmit={submit} onFocusChange={focused.set} onCompositionChange={composing.set} trailing={
          <If when={query()}>
            <IconButton icon="close" size="small" label={t("settings.clearSearch")} testID="settings-clear-search" onPress={clear} />
          </If>
        } />
    </View>
  );
}

function Nav(props: { compact?: boolean; field: (ref: InputRef) => void }) {
  const refs = new Map<SettingsPage, ViewRef>();
  const edges = scrollEdges();
  const move = (page: SettingsPage, event: KeyEvent) => {
    const index = sections.findIndex((section) => section.page === page);
    const target = moveInList(sections, index, event);
    if (target) revealAndFocus(refs.get(target.page));
  };
  return (
    <NavRows.Provider value={true}>
      <View testID="settings-nav" class="h-full w-full flex-col bg-sidebar px-2 pb-2">
        <SidebarHeader settings />
        <ListItem testID="settings-back" icon="arrow-left" label={t("settings.back")} tone="3" onPress={closeSettings} />
        <View class="h-1.5" />
        <Search field={props.field} />
        <Scroll scrollbar={scrollbarTheme} smoothWheel bounces={edges.limit() > 0} class="flex-1" onLayout={edges.view}>
          <View class="w-full" onLayout={edges.content}>
            <If when={props.compact && searching()} else={
              <View class="gap-0.5">
                <Each of={sections} key={(section) => section.page}>
                  {(entry) => {
                    const id = () => `settings-nav-${entry().page}`;
                    const ref = focusOnRequest(id, returnFocus);
                    return (
                      <>
                        <If when={groupStarts.get(entry().page)}>
                          {(group) => (
                            <If when={groupLabels[group()]} else={<View class="my-1.5 h-px bg-line-1" />}>
                              {(label) => <View class="px-2 pb-1 pt-3"><Txt size="small" tone="4">{label()()}</Txt></View>}
                            </If>
                          )}
                        </If>
                        <View captureKeys={listKeys} onKeyDown={(event) => move(entry().page, event)}>
                          <ListItem
                            testID={id()}
                            buttonRef={(button) => {
                              refs.set(entry().page, button);
                              ref(button);
                            }}
                            icon={entry().icon}
                            label={entry().label()}
                            tone="2"
                            selected={settingsPage() === entry().page && !props.compact && !searching()}
                            trailingLabel={entry().page === "agents" && providerUpdateCount() > 0
                              ? <Txt size="small" tone="4" lines={1} tabular>{String(providerUpdateCount())}</Txt>
                              : undefined}
                            onPress={() => openSetting(entry().page, undefined, id())}
                          />
                        </View>
                      </>
                    );
                  }}
                </Each>
              </View>
            }>
              <SettingResults compact />
            </If>
          </View>
        </Scroll>
      </View>
    </NavRows.Provider>
  );
}

function SettingResults(props: { compact?: boolean }) {
  let list: ListRef | undefined;
  const mounted = new Map<string, ViewRef>();
  const reveal = pending();
  watch(() => [searchCursor(), windowSize()] as const, ([id]) => {
    reveal.cancel();
    if (!id) return;
    reveal.frame(() => {
      const view = mounted.get(id);
      if (view) view.reveal({ vertical: "nearest", animated: false });
      else {
        const index = selectedIndex();
        if (index >= 0) list?.scrollToIndex({ index, viewPosition: 0.5, animated: false });
      }
    });
  });
  const initial = () => initialFocusIndex(results(), returnFocus(), ({ row }) => resultID(row));
  return (
    <View testID="settings-results">
      <SettingsHeader title={t("settings.results")} />
      <View classList={{ "pt-2": props.compact === true, "pt-5": props.compact !== true }}>
        <SettingCard>
          <If when={results().length > 0} else={<SettingRow title={t("settings.noResults")} />}>
            <VirtualRows each={results()} keyExtractor={({ section, row }) => `${section.page}:${row.id}`}
              estimatedItemSize={41} initialScrollIndex={initial()} listRef={(value) => { list = value; }}>
              {(match) => {
                const id = resultID(match().row);
                const ref = focusOnRequest(() => id, returnFocus);
                cleanup(() => mounted.delete(id));
                return (
                  <SettingRow
                    dense
                    selected={results()[selectedIndex()]?.row.id === match().row.id}
                    testID={id}
                    rowRef={(view) => { mounted.set(id, view); ref(view); }}
                    title={match().row.label()}
                    onPress={() => openSettingEntry(match().section.page, match().row, resultID(match().row))}
                  >
                    <Txt size="small" tone="4" lines={1}>{match().row.context ?? match().section.label()}</Txt>
                  </SettingRow>
                );
              }}
            </VirtualRows>
          </If>
        </SettingCard>
      </View>
    </View>
  );
}

function Page() {
  return (
    <Each of={sections} key={(section) => section.page}>
      {(section) => <If when={settingsPage() === section().page}>{section().view()}</If>}
    </Each>
  );
}

function Content() {
  let scroll: ScrollRef | undefined;
  const section = () => sections.find((entry) => entry.page === settingsPage());
  watch(() => [settingsPage(), settingsSubpage(), searching()], () => {
    if (!targetRow()) scroll?.scrollTo({ y: 0, animated: false });
  });
  return (
    <View class="relative h-full min-w-0 flex-1 flex-col bg-background">
      <NoticeHost />
      <TitleBar left={isNarrow()} right>
        <If when={isNarrow()}>
          <Button icon="arrow-left" label={settingsSubpage() ? section()?.label() ?? t("nav.settings") : t("nav.settings")} labels={[t("nav.settings")]}
            onPress={backToSettingsNav} testID="settings-narrow-back" />
        </If>
      </TitleBar>
      <Scroll scrollbar={scrollbarTheme} smoothWheel ref={(view) => (scroll = view)} testID="settings-page-scroll" class="flex-1" contentClass="items-center pb-12">
        <View
          testID="settings-content"
          onLayout={({ bounds }) => settingsHeightChanged(bounds.size.height)}
          class="w-full"
          style={{ maxWidth: settingsColumnWidth }}
          classList={{ "px-6 pt-5": !isNarrow() && !isCompact(), "px-4 pt-4": isCompact(), "px-3 pt-2": isNarrow() }}
        >
          <If when={!isNarrow() && searching()} else={<Page />}>
            <SettingResults />
          </If>
        </View>
      </Scroll>
    </View>
  );
}

export function SettingsView() {
  let search: InputRef | undefined;
  const field = (ref: InputRef) => { search = ref; };
  const focus = pending();
  keymap.bind("mod+f", () => {
    if (dialogShown()) return;
    narrowNav.set(true);
    focus.frame(() => {
      search?.focus();
      search?.setSelection(0, query().length);
    });
  }, { when: "always", overFocused: true });
  watch(() => settingsSubpage() || usageSettingsFocus(), (focused) => {
    if (focused) narrowNav.set(false);
  });
  keymap.bind(shortcuts.close, () => {
    if (query()) updateSearch("");
    else if (isNarrow() && !narrowNav()) backToSettingsNav();
    else if (!leaveSubpage()) closeSettings();
  }, { when: "notEditing" });
  return (
    <View testID="settings" class="h-full flex-1 flex-row bg-background">
      <If when={isNarrow()} else={
        <>
          <View class="h-full shrink-0" style={{ width: isCompact() ? 204 : sidebarWidth() }}>
            <Nav field={field} />
          </View>
          <Content />
        </>
      }>
        <If when={narrowNav()} else={<Content />}>
          <View class="h-full flex-1"><Nav compact field={field} /></View>
        </If>
      </If>
    </View>
  );
}
