import { sidebarWidth } from "../sidebar/view";
import { computed, effect, keymap, Scroll, View, type JSX, type KeyEvent, type ScrollRef, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { listKeys, moveInList, revealAndFocus } from "../../lib/input";
import { watch } from "../../lib/reactive";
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
import { settingsTarget, setSettingsTarget } from "../environments/target";
import { shortcuts } from "../../shared/shortcuts";
import { setSettingsOpen, settingsPage, showWorktreeSettingsFirst, usageSettingsFocus, type SettingsPage } from "../../shared/dialogs";
import { AboutPage, aboutRows } from "./pages/About";
import { BrowserPage, browserSettingsPage, browserSettingsRows } from "./pages/Browser";
import { ChatPage, chatRows } from "./pages/Chat";
import { DiffsPage, diffSettingsPage, diffSettingsRows } from "./pages/Diffs";
import { EnvironmentPage, environmentRows } from "./pages/Environment";
import { SharingPage, sharingRows } from "./pages/Sharing";
import { GeneralPage, generalRows } from "./pages/General";
import { ProvidersPage, providersRows } from "./pages/Providers";
import { ShortcutsPage, shortcutsRows } from "./pages/Shortcuts";
import { SourceControlPage, sourceControlRows } from "./pages/SourceControl";
import { UsagePage, usageRows } from "./pages/Usage";
import { WorkspacesPage, workspacesRows } from "./pages/Workspaces";
import { providerPage, showProviders } from "./providers/selection";
import { providerUpdateCount } from "../updates/SettingsUpdates";
import {
  backToSettingsNav,
  closeSettings,
  focusOnRequest,
  initialFocusIndex,
  narrowNav,
  openSetting,
  openSettingEntry,
  query,
  returnFocus,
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
  { page: "shortcuts", group: "app", icon: "keyboard", label: settingText("settings.page.shortcuts").label, rows: shortcutsRows, view: () => <ShortcutsPage /> },
  { page: "providers", group: "agents", icon: "agent", label: settingText("settings.page.providers").label, rows: providersRows, view: () => <ProvidersPage /> },
  { page: "usage", group: "agents", icon: "usage", label: settingText("settings.page.usage").label, rows: usageRows, view: () => <UsagePage /> },
  { page: "chat", group: "agents", icon: "chat", label: settingText("settings.page.chat").label, rows: chatRows, view: () => <ChatPage /> },
  { page: "browser", group: "agents", icon: "web", label: browserSettingsPage.label, rows: browserSettingsRows, view: () => <BrowserPage /> },
  { page: "workspaces", group: "code", icon: "folder", label: settingText("settings.page.workspaces").label, rows: workspacesRows, view: () => <WorkspacesPage /> },
  { page: "source-control", group: "code", icon: "branch", label: settingText("settings.page.sourceControl").label, rows: sourceControlRows, view: () => <SourceControlPage /> },
  { page: "diffs", group: "code", icon: "diff", label: diffSettingsPage.label, rows: diffSettingsRows, view: () => <DiffsPage /> },
  { page: "environment", group: "connections", icon: "laptop", label: settingText("settings.page.environment").label, rows: environmentRows, view: () => <EnvironmentPage /> },
  { page: "sharing", group: "connections", icon: "shield", label: settingText("settings.page.sharing").label, rows: sharingRows, view: () => <SharingPage /> },
  { page: "about", group: "more", icon: "info", label: settingText("settings.page.about").label, rows: aboutRows, view: () => <AboutPage /> },
];

const groupStarts = new Map(sections.flatMap((section, index) => (
  index > 0 && sections[index - 1]?.group !== section.group ? [[section.page, section.group] as const] : []
)));

const searching = () => query().trim().length > 0;
const resultID = (row: SettingEntry) => `settings-result-${row.id}`;
const normalize = (text: string) => text.normalize("NFKC").toLowerCase().trim();

export function openSourceControlSettings() {
  setSettingsTarget(settingsTarget());
  openSetting("source-control");
  setSettingsOpen(true);
}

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

function Search() {
  return (
    <View
      class="mb-2.5 flex-row"
      captureKeys={query() ? ["Escape"] : undefined}
      onKeyDown={(event) => {
        if (event.key === "Escape" && query()) updateSearch("");
      }}
    >
      <SearchField testID="settings-search" value={query()} placeholder={t("settings.search")} onChange={updateSearch} />
    </View>
  );
}

function Nav(props: { compact?: boolean }) {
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
        <Search />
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
                            <If when={groupLabels[group()]} else={<View class="mx-2 my-1.5 h-px bg-line-1" />}>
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
                            trailingLabel={entry().page === "providers" && providerUpdateCount() > 0
                              ? <Txt size="small" tone="4" lines={1} tabular>{String(providerUpdateCount())}</Txt>
                              : undefined}
                            onPress={() => {
                              if (entry().page === "providers") showProviders();
                              openSetting(entry().page, undefined, id());
                            }}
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
  const entries = computed(searchEntries);
  const results = computed(() => {
    const needle = normalize(query());
    const words = needle.split(/\s+/);
    return entries().filter(({ fields }) => words.every((word) => fields.some((field) => field.includes(word))))
      .map(({ section, row, titles }) => ({ section, row, rank: rankOf(titles, needle) }))
      .sort((a, b) => a.rank - b.rank);
  });
  const initial = () => initialFocusIndex(results(), returnFocus(), ({ row }) => resultID(row));
  return (
    <View testID="settings-results">
      <SettingsHeader title={t("settings.results")} />
      <View classList={{ "pt-2": props.compact === true, "pt-5": props.compact !== true }}>
        <SettingCard>
          <If when={results().length > 0} else={<SettingRow title={t("settings.noResults")} />}>
            <VirtualRows each={results()} keyExtractor={({ section, row }) => `${section.page}:${row.id}`}
              estimatedItemSize={isNarrow() ? 44 : 28} initialScrollIndex={initial()}>
              {(match) => {
                const ref = focusOnRequest(() => resultID(match().row), returnFocus);
                return <ListItem
                  testID={resultID(match().row)}
                  buttonRef={ref}
                  label={match().row.label()}
                  trailing={
                    <Txt size="small" tone="4" lines={1}>
                      {match().row.context ?? match().section.label()}
                    </Txt>
                  }
                  onPress={() => {
                    openSettingEntry(match().section.page, match().row, resultID(match().row));
                  }}
                />;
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
  effect(() => {
    if (section()?.page === "providers") providerPage();
    searching();
    if (!targetRow()) scroll?.scrollTo({ y: 0, animated: false });
  });
  return (
    <View class="relative h-full min-w-0 flex-1 flex-col bg-background">
      <NoticeHost />
      <TitleBar left={isNarrow()} right>
        <If when={isNarrow()}>
          <IconButton icon="arrow-left" label={t("settings.back")} onPress={backToSettingsNav} testID="settings-narrow-back" />
          <Txt tone="2" lines={1}>{section()?.label()}</Txt>
        </If>
      </TitleBar>
      <Scroll scrollbar={scrollbarTheme} smoothWheel ref={(view) => (scroll = view)} testID="settings-page-scroll" class="flex-1" contentClass="items-center pb-12">
        <View
          testID="settings-content"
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
  watch(() => showWorktreeSettingsFirst() || usageSettingsFocus(), (focused) => {
    if (focused) narrowNav.set(false);
  });
  keymap.bind(shortcuts.close, () => {
    if (query()) updateSearch("");
    else closeSettings();
  }, { when: "notEditing" });
  return (
    <View testID="settings" class="h-full flex-1 flex-row bg-background">
      <If when={isNarrow()} else={
        <>
          <View class="h-full shrink-0" style={{ width: isCompact() ? 204 : sidebarWidth() }}>
            <Nav />
          </View>
          <Content />
        </>
      }>
        <If when={narrowNav()} else={<Content />}>
          <View class="h-full flex-1"><Nav compact /></View>
        </If>
      </If>
    </View>
  );
}
