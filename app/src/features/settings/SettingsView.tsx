import { computed, effect, keymap, Scroll, View, type KeyEvent, type ScrollRef, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { SidebarHeader } from "../shell/Chrome";
import type { IconName } from "../../ui/icons";
import { IconButton } from "../../ui/IconButton";
import { isCompact, isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { SearchField } from "../../ui/TextField";
import { SettingCard, SettingRow, SettingsHeader } from "../../ui/Setting";
import { TitleBar } from "../../ui/TitleBar";
import { Txt } from "../../ui/Txt";
import { localEnvironment } from "../../store/session";
import { setSettingsOpen, settingsPage, showWorktreeSettingsFirst, usageSettingsFocus, type SettingsPage } from "../../shared/dialogs";
import { AboutPage, aboutRows } from "./pages/About";
import { ArchivedPage, archivedRows } from "./pages/Archived";
import { ChatPage, chatRows } from "./pages/Chat";
import { EnvironmentPage, environmentRows, loadDaemonInfo } from "./pages/Environment";
import { GeneralPage, generalRows } from "./pages/General";
import { ProvidersPage, providersRows } from "./pages/Providers";
import { ShortcutsPage, shortcutsRows } from "./pages/Shortcuts";
import { UsagePage, usageRows } from "./pages/Usage";
import { WorkspacesPage, workspacesRows } from "./pages/Workspaces";
import { providerPage, selectProvider, showProviders } from "./providers/selection";
import {
  backToSettingsNav,
  closeSettings,
  focusOnRequest,
  narrowNav,
  openSetting,
  query,
  returnFocus,
  revealAndFocus,
  targetRow,
  updateSearch,
} from "./navigation";
import type { SettingEntry, SettingsLocale } from "./rows";


type Section = {
  page: SettingsPage;
  icon: IconName;
  label: (locale?: SettingsLocale) => string;
  rows: () => SettingEntry[];
};

const sections: Section[] = [
  { page: "general", icon: "preferences", label: (locale) => t("settings.page.general", locale ? { locale } : undefined), rows: generalRows },
  { page: "providers", icon: "agent", label: (locale) => t("settings.page.providers", locale ? { locale } : undefined), rows: providersRows },
  { page: "usage", icon: "usage", label: (locale) => t("settings.page.usage", locale ? { locale } : undefined), rows: usageRows },
  { page: "chat", icon: "chat", label: (locale) => t("settings.page.chat", locale ? { locale } : undefined), rows: chatRows },
  { page: "workspaces", icon: "folder", label: (locale) => t("settings.page.workspaces", locale ? { locale } : undefined), rows: workspacesRows },
  { page: "archived", icon: "archive", label: (locale) => t("settings.page.archived", locale ? { locale } : undefined), rows: archivedRows },
  { page: "shortcuts", icon: "keyboard", label: (locale) => t("settings.page.shortcuts", locale ? { locale } : undefined), rows: shortcutsRows },
  { page: "environment", icon: "laptop", label: (locale) => t("settings.page.environment", locale ? { locale } : undefined), rows: environmentRows },
  { page: "about", icon: "info", label: (locale) => t("settings.page.about", locale ? { locale } : undefined), rows: aboutRows },
];

const sectionKeys = ["ArrowDown", "ArrowUp", "Home", "End"];
const searching = () => query().trim().length > 0;
const resultID = (row: SettingEntry) => `settings-result-${row.id}`;
const normalize = (text: string) => text.normalize("NFKC").toLowerCase().trim();

export function openProviderSettings(id?: string) {
  if (id) selectProvider(id);
  else showProviders();
  openSetting("providers");
  setSettingsOpen(true);
}

function matches() {
  const needle = normalize(query());
  const words = needle.split(/\s+/);
  return sections.flatMap((section) =>
    section.rows().flatMap((row) => {
      const titles = (["en", "zh-CN"] as const).map((locale) => normalize(row.label(locale)));
      const terms = (["en", "zh-CN"] as const).flatMap((locale) => [section.label(locale), ...row.terms(locale)]);
      const fields = [...titles, ...terms.map(normalize), normalize(row.context ?? ""), normalize(row.id)];
      if (!words.every((word) => fields.some((field) => field.includes(word)))) return [];
      const rank = titles.includes(needle) ? 0 : titles.some((title) => title.startsWith(needle)) ? 1
        : titles.some((title) => title.includes(needle)) ? 2 : 3;
      return [{ section, row, rank }];
    }),
  ).sort((a, b) => a.rank - b.rank);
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
  const move = (page: SettingsPage, event: KeyEvent) => {
    if (event.modifiers.alt || event.modifiers.control || event.modifiers.platform) return;
    const index = sections.findIndex((section) => section.page === page);
    const last = sections.length - 1;
    const next = event.key === "ArrowDown" ? Math.min(index + 1, last)
      : event.key === "ArrowUp" ? Math.max(index - 1, 0)
      : event.key === "Home" ? 0
      : event.key === "End" ? last
      : undefined;
    const target = next === undefined ? undefined : sections[next];
    if (target) revealAndFocus(refs.get(target.page));
  };
  return (
    <View testID="settings-nav" class="h-full w-full flex-col bg-sidebar px-2 pb-2">
      <SidebarHeader settings />
      <ListItem testID="settings-back" icon="arrow-left" label={t("settings.back")} tone="3" onPress={closeSettings} />
      <View class="h-1.5" />
      <Search />
      <Scroll class="flex-1">
        <If when={props.compact && searching()} else={
          <View class="gap-0.5">
            <Each of={sections} key={(section) => section.page}>
              {(entry) => {
                const id = () => `settings-nav-${entry().page}`;
                const ref = focusOnRequest(id, returnFocus);
                return (
                  <>
                    <If when={entry().page === "shortcuts"}><View class="mx-2 my-1.5 h-px bg-line-1" /></If>
                    <View captureKeys={sectionKeys} onKeyDown={(event) => move(entry().page, event)}>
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
          <Results compact />
        </If>
      </Scroll>
    </View>
  );
}

function Results(props: { compact?: boolean }) {
  const results = computed(matches);
  return (
    <View testID="settings-results">
      <SettingsHeader title={t("settings.results")} />
      <View classList={{ "pt-2": props.compact === true, "pt-6": props.compact !== true }}>
        <SettingCard>
          <If when={results().length > 0} else={<SettingRow title={t("settings.noResults")} />}>
            <Each of={results()} key={({ section, row }) => `${section.page}:${row.id}`}>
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
                    match().row.open?.();
                    openSetting(match().section.page, match().row.id, resultID(match().row));
                  }}
                />;
              }}
            </Each>
          </If>
        </SettingCard>
      </View>
    </View>
  );
}

function Page() {
  return (
    <>
      <If when={settingsPage() === "general"}><GeneralPage /></If>
      <If when={settingsPage() === "providers"}><ProvidersPage /></If>
      <If when={settingsPage() === "usage"}><UsagePage /></If>
      <If when={settingsPage() === "chat"}><ChatPage /></If>
      <If when={settingsPage() === "workspaces"}><WorkspacesPage /></If>
      <If when={settingsPage() === "archived"}><ArchivedPage /></If>
      <If when={settingsPage() === "shortcuts"}><ShortcutsPage /></If>
      <If when={settingsPage() === "environment"}><EnvironmentPage /></If>
      <If when={settingsPage() === "about"}><AboutPage /></If>
    </>
  );
}

function Content() {
  let scroll: ScrollRef | undefined;
  const section = () => sections.find((entry) => entry.page === settingsPage());
  const wide = () => {
    const page = settingsPage();
    return !(searching() && !isNarrow()) && (page === "providers" || page === "usage") ? page : undefined;
  };
  effect(() => {
    if (section()?.page === "providers") providerPage();
    searching();
    if (!targetRow()) scroll?.scrollTo({ y: 0, animated: false });
  });
  return (
    <View class="h-full min-w-0 flex-1 flex-col bg-background">
      <TitleBar>
        <If when={isNarrow()}>
          <IconButton icon="arrow-left" label={t("settings.back")} onPress={backToSettingsNav} testID="settings-narrow-back" />
          <Txt tone="2" lines={1}>{section()?.label()}</Txt>
        </If>
      </TitleBar>
      <Scroll ref={(view) => (scroll = view)} testID="settings-page-scroll" class="flex-1" contentClass="items-center pb-12">
        <View
          testID="settings-content"
          class="w-full"
          classList={{ "max-w-[800px]": wide() === "providers", "max-w-[880px]": wide() === "usage", "max-w-[680px]": wide() === undefined, "px-6 pt-5": !isNarrow() && !isCompact(), "px-4 pt-4": isCompact(), "px-3 pt-2": isNarrow() }}
        >
          <If when={!isNarrow() && searching()} else={<Page />}>
            <Results />
          </If>
        </View>
      </Scroll>
    </View>
  );
}

export function SettingsView() {
  const online = computed(() => localEnvironment()?.connection === "online");
  effect(() => {
    if (online()) loadDaemonInfo();
  });
  effect(() => {
    if (showWorktreeSettingsFirst() || usageSettingsFocus()) narrowNav.set(false);
  });
  keymap.bind("escape", () => {
    if (query()) updateSearch("");
    else closeSettings();
  }, { when: "notEditing" });
  return (
    <View testID="settings" class="h-full flex-1 flex-row bg-background">
      <If when={isNarrow()} else={
        <>
          <View class="h-full shrink-0" classList={{ "w-[240px]": !isCompact(), "w-[204px]": isCompact() }}>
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
