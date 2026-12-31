import { defaultEnvId, hasPermission, settingsIn } from "../../../store/session";
import { AgentBrowserSource, sourceEntry } from "./AgentBrowserSource";
import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../../lib/reactive";
import { appearanceOptions, browserAccessHint, browserProfiles, viewportOptions, zoomLevels } from "../../../shared/browser";
import { confirmAndRun } from "../../../shared/confirm";
import { failureText } from "../../../shared/failures";
import { persist } from "../../../shared/feedback";
import { nativeBrowser, saveBrowserSettings, supportsBrowser } from "../../../store/browser";
import type { BrowserProfileView, BrowserSearch } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Dialog, DialogField, DialogNotice } from "../../../ui/Dialog";
import { Icon } from "../../../ui/Icon";
import { ContextMenu, Menu, MenuIconTrigger, MenuItem } from "../../../ui/Menu";
import { RowEnd, SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { settingsSubpage } from "../../../shared/dialogs";
import { scopedSettings, settingsWritable, settingsTarget } from "../../environments/target";
import { openSubpage } from "../navigation";
import { LinkRow, SegmentedRow, SelectRow, settingText, SwitchRow } from "../rows";
import { SettingsScope } from "../SettingsScope";
import { SubpageHeader } from "../SubpageHeader";

export const browserSettingsPage = settingText("browser.title");
const rows = {
  access: settingText("settings.browser.access"),
  profile: settingText("settings.browser.profile", { keywords: ["Cookie", "Incognito"], aliases: ["browser.addProfile", "browser.private"] }),
  links: settingText("browser.links"),
  search: settingText("browser.searchEngine", { keywords: ["Google", "DuckDuckGo", "Bing"] }),
  viewport: settingText("browser.viewport", { aliases: ["browser.phone", "browser.tablet", "browser.desktop"] }),
  zoom: settingText("browser.zoom"),
  appearance: settingText("browser.appearance"),
  source: sourceEntry,
};
const current = () => scopedSettings().browser;
const offersProfiles = () => current().source !== "connected" && current().source !== "disabled";
export const browserSettingsRows = () => [
  rows.access,
  ...(current().source !== "disabled" ? [rows.source] : []),
  ...(offersProfiles() ? [rows.profile] : []),
  ...(nativeBrowser ? [rows.links, rows.search, rows.viewport, rows.zoom, rows.appearance] : []),
];

const disabled = () => !settingsWritable() || !supportsBrowser(settingsTarget());
const save = (patch: Parameters<typeof saveBrowserSettings>[1]) => saveBrowserSettings(settingsTarget(), patch);

type Edit = { kind: "name"; profile?: BrowserProfileView } | { kind: "search" };

function Editor(props: { edit: Edit; close: () => void }) {
  const search = props.edit.kind === "search";
  const target = search ? defaultEnvId : settingsTarget;
  const envId = target();
  const blocked = search ? () => !hasPermission(target(), "settingsWrite") : disabled;
  const profile = props.edit.kind === "name" ? props.edit.profile : undefined;
  const value = signal(search ? settingsIn(envId).browser.customSearchUrl : profile?.name ?? "");
  const label = () => search ? t("browser.searchUrl") : t("browser.profileName");
  const error = signal("");
  const nameTitle = () => profile ? t("browser.renameProfile") : t("browser.addProfile");
  const submit = task(async () => {
    if (blocked() || !value().trim() || target() !== envId) return;
    const name = value().trim();
    const named = profile ? { kind: "rename_profile" as const, id: profile.id, name } : { kind: "add_profile" as const, name };
    const result = await saveBrowserSettings(envId, search ? { kind: "search", engine: "custom", url: name } : named);
    if (result.ok) props.close();
    else if (result.code !== "invalidParams") error.set(failureText(result.code));
    else error.set(search ? t("browser.searchUrlHint") : t("browser.profileNameInvalid"));
  });
  return (
    <Dialog open size="small" title={search ? label() : nameTitle()}
      testID="browser-profile-editor" dismissLabel={t("common.cancel")} busy={submit.busy()} onSubmit={() => void submit()}
      onOpenChange={(open) => { if (!open) props.close(); }}
      actions={<Button label={t("browser.saved")} testID="browser-editor-save" variant="solid" onPress={() => void submit()}
        disabled={blocked() || !value().trim()} busy={submit.busy()} />}>
      <DialogField label={label()} hint={search ? t("browser.searchUrlHint") : undefined}>
        <TextField value={value()} label={label()} placeholder={search ? "https://example.org/?q=%s" : label()} width="full" testID="browser-editor-input"
          autoFocus onEdit={(next) => { error.set(""); value.set(next); }} />
      </DialogField>
      <If when={error()}>{(message) => <DialogNotice tone="error" title={message()} testID="browser-editor-error" />}</If>
    </Dialog>
  );
}

async function removeProfile(profile: BrowserProfileView) {
  const env = settingsTarget();
  await confirmAndRun({
    title: t("browser.removeProfile"),
    action: t("browser.removeProfile"),
    target: { icon: "web", name: profile.name },
    body: t("browser.removeConfirm", { name: profile.name }),
    destructive: true,
    atOnce: true,
  }, async () => {
    const present = current().profiles.some((p) => p.id === profile.id && p.name === profile.name);
    if (disabled() || settingsTarget() !== env || !present) return { ok: true };
    return saveBrowserSettings(env, { kind: "remove_profile", id: profile.id });
  });
}

function ProfilesPage() {
  const edit = signal<Edit | null>(null);
  return (
    <View testID="settings-page-browser">
      <SubpageHeader parent={browserSettingsPage.label()} title={t("browser.profiles")} description={t("browser.profilesHint")} trailing={
        <>
          <SettingsScope />
          <Button label={t("browser.addProfile")} icon="plus" variant="outline" testID="browser-profile-add"
            disabled={disabled() || current().profiles.length >= 24} onPress={() => edit.set({ kind: "name" })} />
        </>
      } />
      <SettingGroup>
        <Each of={browserProfiles(current())} key={(profile) => profile.id}>
          {(profile) => {
            const selected = () => profile().id === current().defaultProfile;
            const canEdit = () => current().profiles.some((p) => p.id === profile().id);
            const items = () => (
              <>
                <MenuItem icon="rename" label={t("more.rename")} asks testID="browser-profile-rename" disabled={disabled()} onSelect={() => edit.set({ kind: "name", profile: profile() })} />
                <MenuItem icon="trash" label={t("menu.remove")} asks testID="browser-profile-remove" disabled={disabled()} destructive onSelect={() => void removeProfile(profile())} />
              </>
            );
            const row = () => (
              <SettingRow title={profile().name} leading={<Icon name={profile().id === "incognito" ? "shield" : "web"} tone="3" size={16} />}>
                <If when={selected()} else={
                  <Button label={t("settings.browser.useProfile")} variant="outline" disabled={disabled()} testID={`browser-profile-use-${profile().id}`}
                    onPress={() => persist(save({ kind: "default_profile", id: profile().id }))} />
                }>
                  <Txt size="small" tone="3">{t("settings.browser.profileInUse")}</Txt>
                </If>
                <If when={canEdit()}>
                  <RowEnd><Menu label={t("browser.profileMenu", { name: profile().name })} align="end"
                    trigger={<MenuIconTrigger icon="more" testID={`browser-profile-${profile().id}`} />}>
                    {items()}
                  </Menu></RowEnd>
                </If>
              </SettingRow>
            );
            return <ContextMenu disabled={!canEdit()} trigger={row()}>{items()}</ContextMenu>;
          }}
        </Each>
      </SettingGroup>
      <If when={edit()}>{(editing) => <Editor edit={editing()} close={() => edit.set(null)} />}</If>
    </View>
  );
}

const engines: Record<BrowserSearch, () => string> = {
  google: () => "Google",
  duckDuckGo: () => "DuckDuckGo",
  bing: () => "Bing",
  brave: () => "Brave",
  kagi: () => "Kagi",
  ecosia: () => "Ecosia",
  custom: () => t("browser.custom"),
};

function Browsing() {
  const current = () => settingsIn(defaultEnvId()).browser;
  const disabled = () => !hasPermission(defaultEnvId(), "settingsWrite");
  const save = (patch: Parameters<typeof saveBrowserSettings>[1]) => saveBrowserSettings(defaultEnvId(), patch);
  const edit = signal<Edit | null>(null);
  return (
    <>
      <SettingGroup label={t("browser.browsing")}>
        <SegmentedRow entry={rows.links} description={t("browser.linksHint")} testID="setting-browser-links" disabled={disabled()}
          value={current().linkTarget} options={[{ value: "app", label: t("app.title") }, { value: "system", label: t("browser.external") }]}
          save={(target) => save({ kind: "link_target", target })} />
        <SelectRow entry={rows.search} description={t("browser.searchHint")} testID="setting-browser-search" disabled={disabled()}
          value={current().searchEngine} options={(Object.keys(engines) as BrowserSearch[]).map((value) => ({ value, label: engines[value]() }))}
          save={async (engine) => {
            if (engine === "custom") {
              edit.set({ kind: "search" });
              return;
            }
            return save({ kind: "search", engine });
          }} />
        <If when={current().searchEngine === "custom"}>
          <SettingRow title={t("browser.searchUrl")} description={current().customSearchUrl} disabled={disabled()} onPress={() => edit.set({ kind: "search" })}>
            <Icon name="rename" size={16} tone="3" />
          </SettingRow>
        </If>
      </SettingGroup>
      <SettingGroup label={t("settings.browser.newTabs")}>
        <SelectRow entry={rows.viewport} testID="setting-browser-viewport" value={current().viewport} options={viewportOptions()} disabled={disabled()}
          save={(viewport) => save({ kind: "viewport", viewport })} />
        <SelectRow entry={rows.zoom} testID="setting-browser-zoom" value={String(current().zoom)} disabled={disabled()}
          options={zoomLevels.map((zoom) => ({ value: String(zoom), label: `${zoom}%` }))}
          save={(zoom) => save({ kind: "zoom", zoom: Number(zoom) })} />
        <SelectRow entry={rows.appearance} testID="setting-browser-appearance" value={current().appearance} options={appearanceOptions()}
          disabled={disabled()} save={(appearance) => save({ kind: "appearance", appearance })} />
      </SettingGroup>
      <If when={edit()}>{(editing) => <Editor edit={editing()} close={() => edit.set(null)} />}</If>
    </>
  );
}

function AgentAccess() {
  const allowed = () => current().source !== "disabled" && current().agentAccess;
  const allow = async (enabled: boolean) => {
    const envId = settingsTarget();
    if (enabled && current().source === "disabled") {
      const found = await saveBrowserSettings(envId, { kind: "source", source: "automatic" });
      if (!found.ok) return found;
    }
    return saveBrowserSettings(envId, { kind: "agent_access", enabled });
  };
  const profile = () => browserProfiles(current()).find((entry) => entry.id === current().defaultProfile)?.name;
  return (
    <SettingGroup label={t("settings.browser.forAgents")} trailing={<SettingsScope />}>
      <SwitchRow entry={rows.access} testID="setting-browser-access" checked={allowed()} disabled={disabled()}
        description={browserAccessHint(settingsTarget()) ?? (settingsWritable() ? undefined : t("browser.noSettingsAccess"))} save={allow} />
      <AgentBrowserSource disabled={disabled()} />
      <If when={offersProfiles()}>
        <LinkRow entry={rows.profile} testID="setting-browser-profile" detail={profile()} onPress={() => openSubpage({ kind: "browserProfiles" })} />
      </If>
    </SettingGroup>
  );
}

export function BrowserPage() {
  return (
    <If when={settingsSubpage()?.kind === "browserProfiles"} else={
      <View testID="settings-page-browser">
        <SettingsHeader title={browserSettingsPage.label()} />
        {nativeBrowser && <Browsing />}
        <AgentAccess />
      </View>
    }>
      <ProfilesPage />
    </If>
  );
}
