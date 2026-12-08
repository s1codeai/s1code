import { computed, effect, keymap, Scroll, View, type JSX, type KeyEvent, type ScrollRef, type ViewRef } from "nsh";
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
import { localOnline } from "../../store/session";
import { shortcuts } from "../../shared/shortcuts";
import { setSettingsOpen, settingsPage, showWorktreeSettingsFirst, usageSettingsFocus, type SettingsPage } from "../../shared/dialogs";
import { AboutPage, aboutRows } from "./pages/About";
import { ArchivedPage, archivedRows } from "./pages/Archived";
import { ChatPage, chatRows } from "./pages/Chat";
import { DiffsPage, diffSettingsPage, diffSettingsRows } from "./pages/Diffs";
import { loadDaemonInfo } from "./daemon";
import { EnvironmentPage, environmentRows } from "./pages/Environment";
import { SharingPage, sharingRows } from "./pages/Sharing";
import { GeneralPage, generalRows } from "./pages/General";
import { ProvidersPage, providersRows } from "./pages/Providers";
import { ShortcutsPage, shortcutsRows } from "./pages/Shortcuts";
import { SourceControlPage, sourceControlRows } from "./pages/SourceControl";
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
import { settingText, type SettingEntry, type SettingsLocale } from "./rows";
import { AccountButton } from "../environments/Account";

type Section = {
  page: SettingsPage;
  icon: IconName;
  label: (locale?: SettingsLocale) => string;
  rows: () => SettingEntry[];
  view: () => JSX.Element;
};

const sections: Section[] = [
  { page: "general", icon: "preferences", label: settingText("settings.page.general").label, rows: generalRows, view: () => <GeneralPage /> },
  { page: "providers", icon: "agent", label: settingText("settings.page.providers").label, rows: providersRows, view: () => <ProvidersPage /> },
  { page: "usage", icon: "usage", label: settingText("settings.page.usage").label, rows: usageRows, view: () => <UsagePage /> },
  { page: "chat", icon: "chat", label: settingText("settings.page.chat").label, rows: chatRows, view: () => <ChatPage /> },
  { page: "workspaces", icon: "folder", label: settingText("settings.page.workspaces").label, rows: workspacesRows, view: () => <WorkspacesPage /> },
  { page: "source-control", icon: "branch", label: settingText("settings.page.sourceControl").label, rows: sourceControlRows, view: () => <SourceControlPage /> },
  { page: "diffs", icon: "diff", label: diffSettingsPage.label, rows: diffSettingsRows, view: () => <DiffsPage /> },
  { page: "archived", icon: "archive", label: settingText("settings.page.archived").label, rows: archivedRows, view: () => <ArchivedPage /> },
  { page: "shortcuts", icon: "keyboard", label: settingText("settings.page.shortcuts").label, rows: shortcutsRows, view: () => <ShortcutsPage /> },
  { page: "environment", icon: "laptop", label: settingText("settings.page.environment").label, rows: environmentRows, view: () => <EnvironmentPage /> },
  { page: "sharing", icon: "shield", label: settingText("settings.page.sharing").label, rows: sharingRows, view: () => <SharingPage /> },
  { page: "about", icon: "info", label: settingText("settings.page.about").label, rows: aboutRows, view: () => <AboutPage /> },
];

const sectionMoves = new Map<string, (index: number, last: number) => number>([
  ["ArrowDown", (index, last) => Math.min(index + 1, last)],
  ["ArrowUp", (index) => Math.max(index - 1, 0)],
  ["Home", () => 0],
  ["End", (_, last) => last],
]);
const sectionKeys = [...sectionMoves.keys()];
const searching = () => query().trim().length > 0;
const resultID = (row: SettingEntry) => `settings-result-${row.id}`;
const normalize = (text: string) => text.normalize("NFKC").toLowerCase().trim();

export function openProviderSettings(id?: string) {
  if (id) selectProvider(id);
  else showProviders();
  openSetting("providers");
  setSettingsOpen(true);
}

export function openSourceControlSettings() {
  openSetting("source-control");
  setSettingsOpen(true);
}

function rankOf(titles: string[], needle: string): number {
  if (titles.includes(needle)) return 0;
  if (titles.some((title) => title.startsWith(needle))) return 1;
  return titles.some((title) => title.includes(needle)) ? 2 : 3;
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
      return [{ section, row, rank: rankOf(titles, needle) }];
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
    const step = sectionMoves.get(event.key);
    const target = step ? sections[step(index, sections.length - 1)] : undefined;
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
                    <If when={entry().page === "environment"}>
                      <View class="px-2 pb-1 pt-3"><Txt size="small" tone="4">{t("settings.group.connections")}</Txt></View>
                    </If>
                    <If when={entry().page === "about"}><View class="mx-2 my-1.5 h-px bg-line-1" /></If>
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
          <SettingResults compact />
        </If>
      </Scroll>
      <AccountButton />
    </View>
  );
}

function SettingResults(props: { compact?: boolean }) {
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
    <Each of={sections} key={(section) => section.page}>
      {(section) => <If when={settingsPage() === section().page}>{section().view()}</If>}
    </Each>
  );
}

function Content() {
  let scroll: ScrollRef | undefined;
  const section = () => sections.find((entry) => entry.page === settingsPage());
  const wide = () => {
    const page = settingsPage();
    return !(searching() && !isNarrow()) && (page === "providers" || page === "usage" || page === "environment") ? page : undefined;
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
          classList={{ "max-w-[800px]": wide() === "providers", "max-w-[880px]": wide() === "usage", "max-w-[1080px]": wide() === "environment", "max-w-[680px]": wide() === undefined, "px-6 pt-5": !isNarrow() && !isCompact(), "px-4 pt-4": isCompact(), "px-3 pt-2": isNarrow() }}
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
  const online = computed(() => localOnline());
  effect(() => {
    if (online()) loadDaemonInfo();
  });
  effect(() => {
    if (showWorktreeSettingsFirst() || usageSettingsFocus()) narrowNav.set(false);
  });
  keymap.bind(shortcuts.close, () => {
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
