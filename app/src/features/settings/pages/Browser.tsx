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
import { Menu, MenuIconTrigger, MenuItem } from "../../../ui/Menu";
import { SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { scopedSettings, settingsWritable, settingsProject, settingsProjectId, settingsTarget } from "../../environments/target";
import { targetRow } from "../navigation";
import { Row, SelectRow, settingText, SwitchRow } from "../rows";
import { SettingDisclosure } from "../SettingDisclosure";
import { SettingsScope } from "../SettingsScope";

export const browserSettingsPage = settingText("browser.title");
const rows = {
  access: settingText("browser.access", { projectScoped: true }),
  profiles: settingText("browser.profiles", { keywords: ["Cookie", "Incognito"], aliases: ["browser.addProfile", "browser.private"] }),
  links: settingText("browser.links"),
  floating: settingText("browser.floating"),
  search: settingText("browser.searchEngine", { keywords: ["Google", "DuckDuckGo", "Bing"] }),
  viewport: settingText("browser.viewport", { aliases: ["browser.phone", "browser.tablet", "browser.desktop"] }),
  zoom: settingText("browser.zoom"),
  appearance: settingText("browser.appearance"),
  source: sourceEntry,
};
export const browserSettingsRows = () => nativeBrowser ? Object.values(rows) : [rows.source, rows.access, rows.profiles];

const current = () => scopedSettings().browser;
const disabled = () => !settingsWritable() || !supportsBrowser(settingsTarget());
const save = (patch: Parameters<typeof saveBrowserSettings>[1]) => saveBrowserSettings(settingsTarget(), patch);
const reset = (visible: boolean, patch: Parameters<typeof saveBrowserSettings>[1]) => ({ visible, disabled: disabled(), save: () => save(patch) });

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
  }, async () => {
    const present = current().profiles.some((p) => p.id === profile.id && p.name === profile.name);
    if (disabled() || settingsTarget() !== env || !present) return { ok: true };
    return saveBrowserSettings(env, { kind: "remove_profile", id: profile.id });
  });
}

function Profiles(props: { edit: (edit: Edit) => void }) {
  return (
    <Row entry={rows.profiles} description={t("browser.profilesHint")} body={
      <View class="gap-1">
        <Each of={browserProfiles(current())} key={(profile) => profile.id}>
          {(profile) => {
            const selected = () => profile().id === current().defaultProfile;
            const canEdit = () => current().profiles.some((p) => p.id === profile().id);
            return (
              <View class="min-h-9 flex-row items-center gap-2 rounded-(--radius-row) bg-background pl-2.5 pr-1">
                <Icon name={profile().id === "incognito" ? "shield" : "web"} tone="3" size={14} />
                <Txt lines={1} shrink>{profile().name}</Txt>
                <If when={selected()}><Icon name="check" size={14} tone="success" /></If>
                <View class="flex-1" />
                <Menu label={t("browser.profileMenu", { name: profile().name })} align="end" width="narrow"
                  trigger={<MenuIconTrigger icon="more" testID={`browser-profile-${profile().id}`} size={26} iconSize={14} />}>
                  <MenuItem label={t("browser.setDefault")} disabled={disabled() || selected()} checked={selected()} checkable testID="browser-profile-default-action"
                    onSelect={() => persist(save({ kind: "default_profile", id: profile().id }))} />
                  <If when={canEdit()}>
                    <MenuItem label={t("more.rename")} testID="browser-profile-rename" disabled={disabled()} onSelect={() => props.edit({ kind: "name", profile: profile() })} />
                    <MenuItem label={t("browser.removeProfile")} testID="browser-profile-remove" disabled={disabled()} destructive onSelect={() => void removeProfile(profile())} />
                  </If>
                </Menu>
              </View>
            );
          }}
        </Each>
      </View>
    }>
      <Button label={t("browser.addProfile")} icon="plus" variant="outline" testID="browser-profile-add" size="small"
        disabled={disabled() || current().profiles.length >= 24} onPress={() => props.edit({ kind: "name" })} />
    </Row>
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
  const defaults = () => settingsIn(defaultEnvId()).browserDefaults;
  const disabled = () => !hasPermission(defaultEnvId(), "settingsWrite");
  const save = (patch: Parameters<typeof saveBrowserSettings>[1]) => saveBrowserSettings(defaultEnvId(), patch);
  const reset = (visible: boolean, patch: Parameters<typeof saveBrowserSettings>[1]) => ({ visible, disabled: disabled(), save: () => save(patch) });
  const edit = signal<Edit | null>(null);
  return (
    <SettingGroup label={t("browser.browsing")}>
      <SelectRow entry={rows.links} description={t("browser.linksHint")} testID="setting-browser-links" disabled={disabled()}
        value={current().linkTarget} options={[{ value: "app", label: t("app.title") }, { value: "system", label: t("browser.external") }]}
        save={(target) => save({ kind: "link_target", target })}
        reset={reset(current().linkTarget !== defaults().linkTarget, { kind: "link_target", target: defaults().linkTarget })} />
      <SwitchRow entry={rows.floating} description={t("browser.floatingHint")} testID="setting-browser-floating" disabled={disabled()}
        checked={current().floatingPreview} save={(enabled) => save({ kind: "floating_preview", enabled })} />
      <SelectRow entry={rows.search} description={t("browser.searchHint")} testID="setting-browser-search" disabled={disabled()}
        value={current().searchEngine} options={(Object.keys(engines) as BrowserSearch[]).map((value) => ({ value, label: engines[value]() }))}
        reset={reset(current().searchEngine !== defaults().searchEngine, { kind: "search", engine: defaults().searchEngine })}
        save={async (engine) => {
          if (engine === "custom") {
            edit.set({ kind: "search" });
            return;
          }
          return save({ kind: "search", engine });
        }} />
      <If when={current().searchEngine === "custom"}>
        <SettingRow title={t("browser.searchUrl")} description={current().customSearchUrl} disabled={disabled()} onPress={() => edit.set({ kind: "search" })}>
          <Icon name="rename" size={14} tone="3" />
        </SettingRow>
      </If>
      <SettingDisclosure title={t("browser.advanced")} testID="setting-browser-advanced"
        targeted={[rows.viewport, rows.zoom, rows.appearance].some((row) => row.id === targetRow())}>
        <SelectRow entry={rows.viewport} testID="setting-browser-viewport" value={current().viewport} options={viewportOptions()} disabled={disabled()}
          save={(viewport) => save({ kind: "viewport", viewport })} />
        <SelectRow entry={rows.zoom} testID="setting-browser-zoom" value={String(current().zoom)} disabled={disabled()}
          options={zoomLevels.map((zoom) => ({ value: String(zoom), label: `${zoom}%` }))}
          save={(zoom) => save({ kind: "zoom", zoom: Number(zoom) })} />
        <SelectRow entry={rows.appearance} testID="setting-browser-appearance" value={current().appearance} options={appearanceOptions()}
          disabled={disabled()} save={(appearance) => save({ kind: "appearance", appearance })} />
      </SettingDisclosure>
      <If when={edit()}>{(editing) => <Editor edit={editing()} close={() => edit.set(null)} />}</If>
    </SettingGroup>
  );
}

export function BrowserPage() {
  const edit = signal<Edit | null>(null);
  const override = () => current().projectAccess.find((row) => row.projectId === settingsProjectId());
  const missing = () => !!settingsProjectId() && !settingsProject();
  const hint = () => settingsProjectId() ? t("browser.projectAccessHint") : t("browser.accessHint");
  return (
    <View testID="settings-page-browser">
      <SettingsHeader title={browserSettingsPage.label()} />
      {nativeBrowser && <Browsing />}
      <SettingGroup label={t("browser.accessGroup")} trailing={<SettingsScope bare projectTestID="settings-browser-project" />}>
        <If when={!settingsProjectId()}><AgentBrowserSource disabled={disabled()} /></If>
        <If when={!missing()} else={<SettingRow title={t("settings.scope.unavailable")} />}>
          <SwitchRow entry={rows.access} testID="setting-browser-access" checked={current().source !== "disabled" && (override()?.enabled ?? current().agentAccess)} disabled={disabled() || current().source === "disabled"}
            description={browserAccessHint(settingsTarget()) ?? (settingsWritable() ? hint() : t("browser.noSettingsAccess"))}
            reset={reset(!!override(), { kind: "project_access", project_id: settingsProjectId() ?? "", enabled: null })}
            save={(enabled) => {
              const project = settingsProjectId();
              return save(project ? { kind: "project_access", project_id: project, enabled } : { kind: "agent_access", enabled });
            }} />
        </If>
        <If when={!settingsProjectId() && current().source !== "connected" && current().source !== "disabled"}>
          <Profiles edit={edit.set} />
        </If>
      </SettingGroup>
      <If when={edit()}>{(editing) => <Editor edit={editing()} close={() => edit.set(null)} />}</If>
    </View>
  );
}
