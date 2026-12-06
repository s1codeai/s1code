import { keymap, Scroll, signal, View } from "nsh";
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
import { showWorktreeSettingsFirst, setSettingsOpen, setSettingsPage, settingsPage, usageSettingsFocus, type SettingsPage } from "../shell/state";
import { AboutPage } from "./pages/About";
import { ProvidersPage, selectProvider } from "./pages/Providers";
import { agents } from "../../store/client";
import { ArchivedPage } from "./pages/Archived";
import { ChatPage } from "./pages/Chat";
import { EnvironmentPage } from "./pages/Environment";
import { GeneralPage } from "./pages/General";
import { ShortcutsPage } from "./pages/Shortcuts";
import { UsagePage } from "./pages/Usage";
import { WorkspacesPage } from "./pages/Workspaces";

type Entry = { page: SettingsPage; icon: IconName };

const primary: Entry[] = [
  { page: "general", icon: "preferences" },
  { page: "providers", icon: "agent" },
  { page: "usage", icon: "usage" },
  { page: "chat", icon: "chat" },
  { page: "workspaces", icon: "folder" },
  { page: "archived", icon: "archive" },
];

const secondary: Entry[] = [
  { page: "shortcuts", icon: "keyboard" },
  { page: "environment", icon: "laptop" },
  { page: "about", icon: "info" },
];

const searchIndex: [SettingsPage, string, () => string][] = [
  ["general", "settings.language", () => t("settings.language")],
  ["general", "settings.theme", () => t("settings.theme")],
  ["general", "settings.timeFormat", () => t("settings.timeFormat")],
  ["general", "settings.notifyApproval", () => t("settings.notifyApproval")],
  ["general", "settings.notifyDone", () => t("settings.notifyDone")],
  ["general", "settings.confirmArchive", () => t("settings.confirmArchive")],
  ["general", "settings.confirmDelete", () => t("settings.confirmDelete")],
  ["providers", "settings.provider.displayName", () => t("settings.provider.displayName")],
  ["providers", "settings.provider.shadowHome", () => t("settings.provider.shadowHome")],
  ["providers", "settings.provider.add", () => t("settings.provider.add")],
  ["providers", "settings.agent.executable", () => t("settings.agent.executable")],
  ["providers", "settings.agent.configDir", () => t("settings.agent.configDir")],
  ["providers", "settings.agent.launchArgs", () => t("settings.agent.launchArgs")],
  ["providers", "settings.agent.autoCompact", () => t("context.autoCompact")],
  ["providers", "settings.agent.env", () => t("settings.agent.env")],
  ["providers", "settings.healthInterval", () => t("settings.healthInterval")],
  ["usage", "usage.group.tokens", () => t("usage.group.tokens")],
  ["usage", "usage.group.breakdown", () => t("usage.group.breakdown")],
  ["usage", "usage.group.prices", () => t("usage.group.prices")],
  ["usage", "usage.group.limits", () => t("usage.group.limits")],
  ["providers", "settings.model.default", () => t("settings.model.default")],
  ["providers", "settings.model.effort", () => t("settings.model.effort")],
  ["providers", "settings.model.fast", () => t("settings.model.fast")],
  ["providers", "settings.model.speed", () => t("settings.model.speed")],
  ["providers", "settings.model.search", () => t("settings.model.search")],
  ["chat", "settings.defaultAgent", () => t("settings.defaultAgent")],
  ["chat", "settings.defaultPermission", () => t("settings.defaultPermission")],
  ["chat", "settings.sendKey", () => t("settings.sendKey")],
  ["chat", "settings.followUp", () => t("settings.followUp")],
  ["workspaces", "settings.workspace.add", () => t("settings.workspace.add")],
  ["workspaces", "settings.workspace.agent", () => t("settings.workspace.agent")],
  ["chat", "settings.worktree.defaultWorkspace", () => t("settings.worktree.defaultWorkspace")],
  ["workspaces", "new.worktree.startFromOrigin", () => t("new.worktree.startFromOrigin")],
  ["workspaces", "settings.worktree.manage", () => t("settings.worktree.manage")],
  ["workspaces", "worktree.cleanup.label", () => t("worktree.cleanup.label")],
  ["workspaces", "settings.worktree.location", () => t("settings.worktree.location")],
  ["archived", "settings.archived.restore", () => t("settings.archived.restore")],
  ["shortcuts", "settings.key.newChat", () => t("settings.key.newChat")],
  ["shortcuts", "settings.key.workbenchPanel", () => t("settings.key.workbenchPanel")],
  ["shortcuts", "settings.key.detailsCard", () => t("settings.key.detailsCard")],
  ["shortcuts", "settings.key.toggleChanges", () => t("settings.key.toggleChanges")],
  ["shortcuts", "settings.key.toggleFiles", () => t("settings.key.toggleFiles")],
  ["shortcuts", "settings.key.closePane", () => t("settings.key.closePane")],
  ["environment", "settings.env.restart", () => t("settings.env.restart")],
  ["environment", "settings.env.keepAwake", () => t("settings.env.keepAwake")],
  ["environment", "settings.env.logs", () => t("settings.env.logs")],
  ["about", "settings.group.versions", () => t("settings.group.versions")],
];

const query = signal("");
const narrowNav = signal(true);

function pageTitle(page: SettingsPage): string {
  switch (page) {
    case "general":
      return t("settings.page.general");
    case "providers":
      return t("settings.page.providers");
    case "chat":
      return t("settings.page.chat");
    case "workspaces":
      return t("settings.page.workspaces");
    case "archived":
      return t("settings.page.archived");
    case "usage":
      return t("settings.page.usage");
    case "shortcuts":
      return t("settings.page.shortcuts");
    case "environment":
      return t("settings.page.environment");
    case "about":
      return t("settings.page.about");
  }
}

function choose(page: SettingsPage) {
  query.set("");
  narrowNav.set(false);
  setSettingsPage(page);
}

export function openProviderSettings(id?: string) {
  if (id) selectProvider(id);
  choose("providers");
  setSettingsOpen(true);
}

export function closeSettings() {
  query.set("");
  narrowNav.set(true);
  setSettingsOpen(false);
}

function Search() {
  return (
    <View class="mb-2.5 flex-row">
      <SearchField
        testID="settings-search"
        value={query()}
        placeholder={t("settings.search")}
        onChange={(value) => {
          query.set(value);
          if (value) narrowNav.set(false);
        }}
      />
    </View>
  );
}

function NavRow(props: { entry: Entry }) {
  return (
    <ListItem
      testID={`settings-nav-${props.entry.page}`}
      icon={props.entry.icon}
      label={pageTitle(props.entry.page)}
      tone="2"
      selected={settingsPage() === props.entry.page && !query() && !(isNarrow() && narrowNav())}
      onPress={() => choose(props.entry.page)}
    />
  );
}

function Nav() {
  return (
    <View testID="settings-nav" class="h-full w-full flex-col bg-sidebar px-2 pb-2">
      <SidebarHeader settings />
      <ListItem testID="settings-back" icon="arrow-left" label={t("settings.back")} tone="3" onPress={closeSettings} />
      <View class="h-1.5" />
      <Search />
      <Scroll class="flex-1">
        <View class="gap-0.5">
          <Each of={primary}>{(entry) => <NavRow entry={entry()} />}</Each>
          <View class="mx-2 my-1.5 h-px bg-line-1" />
          <Each of={secondary}>{(entry) => <NavRow entry={entry()} />}</Each>
        </View>
      </Scroll>
    </View>
  );
}

function Results() {
  const needle = () => query().trim().toLowerCase();
  const matches = () =>
    searchIndex.filter(([page, , label]) => label().toLowerCase().includes(needle()) || pageTitle(page).toLowerCase().includes(needle()));
  const providers = () => agents().filter((agent) => agent.name.toLowerCase().includes(needle()));
  return (
    <View testID="settings-results">
      <SettingsHeader title={t("settings.results")} />
      <View class="pt-6">
        <SettingCard>
          <If when={matches().length > 0 || providers().length > 0} else={<SettingRow title={t("settings.noResults")} />}>
            <Each of={providers()} key={(agent) => agent.agentId}>
              {(agent) => <ListItem label={agent().name}
                trailing={<Txt size="small" tone="4">{t("settings.page.providers")}</Txt>}
                testID={`settings-result-provider-${agent().agentId}`} onPress={() => openProviderSettings(agent().agentId)} />}
            </Each>
            <Each of={matches()} key={([page, key]) => `${page}:${key}`}>
              {(match) => (
                <ListItem
                  label={match()[2]()}
                  trailing={
                    <Txt size="small" tone="4">
                      {pageTitle(match()[0])}
                    </Txt>
                  }
                  onPress={() => choose(match()[0])}
                  testID={`settings-result-${match()[1]}`}
                />
              )}
            </Each>
          </If>
        </SettingCard>
      </View>
    </View>
  );
}

function Page() {
  return (
    <If when={!query().trim()} else={<Results />}>
      <>
        <If when={settingsPage() === "general"}>
          <GeneralPage />
        </If>
        <If when={settingsPage() === "providers"}>
          <ProvidersPage />
        </If>
        <If when={settingsPage() === "chat"}>
          <ChatPage />
        </If>
        <If when={settingsPage() === "workspaces"}>
          <WorkspacesPage />
        </If>
        <If when={settingsPage() === "archived"}>
          <ArchivedPage />
        </If>
        <If when={settingsPage() === "usage"}>
          <UsagePage />
        </If>
        <If when={settingsPage() === "shortcuts"}>
          <ShortcutsPage />
        </If>
        <If when={settingsPage() === "environment"}>
          <EnvironmentPage />
        </If>
        <If when={settingsPage() === "about"}>
          <AboutPage />
        </If>
      </>
    </If>
  );
}

function Content() {
  return (
    <View class="h-full min-w-0 flex-1 flex-col bg-background">
      <TitleBar>
        <If when={isNarrow()}>
          <IconButton icon="arrow-left" label={t("settings.back")} onPress={() => {
            if (query()) query.set("");
            else {
              setSettingsPage(settingsPage());
              narrowNav.set(true);
            }
          }} testID="settings-narrow-back" />
          <Txt tone="2" lines={1}>
            {query() ? t("settings.results") : pageTitle(settingsPage())}
          </Txt>
        </If>
      </TitleBar>
      <Scroll testID="settings-page-scroll" class="flex-1" contentClass="items-center pb-12">
        <View
          testID="settings-content"
          class="w-full"
          classList={{ "max-w-[980px]": settingsPage() === "providers", "max-w-[880px]": !query() && settingsPage() === "usage", "max-w-[680px]": settingsPage() !== "providers" && (!!query() || settingsPage() !== "usage"), "px-6 pt-5": !isNarrow() && !isCompact(), "px-4 pt-4": isCompact(), "px-3 pt-2": isNarrow() }}
        >
          <Page />
        </View>
      </Scroll>
    </View>
  );
}

export function SettingsView() {
  keymap.bind("escape", () => {
    if (query()) query.set("");
    else closeSettings();
  }, { when: "notEditing" });
  return (
    <View testID="settings" class="h-full flex-1 flex-row bg-background">
      <If
        when={isNarrow()}
        else={
          <>
            <View class="h-full shrink-0" classList={{ "w-[240px]": !isCompact(), "w-[204px]": isCompact() }}>
              <Nav />
            </View>
            <Content />
          </>
        }
      >
        <If when={narrowNav() && !query() && !showWorktreeSettingsFirst() && !usageSettingsFocus()} else={<Content />}>
          <View class="h-full flex-1">
            <Nav />
          </View>
        </If>
      </If>
    </View>
  );
}
