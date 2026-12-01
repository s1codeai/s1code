import { View } from "nsh";
import { t } from "nsh/i18n";
import { chooseLocale, localeChoice, type LocaleChoice } from "../../../i18n/locale";
import { chooseTheme, themeChoice, type ThemeChoice } from "../../../ui/appearance";
import { Segmented } from "../../../ui/Segmented";
import { Select } from "../../../ui/Select";
import { SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { Switch } from "../../../ui/Switch";
import { formatClock } from "../../../i18n/format";
import { prefs, setPref, type TimeFormat } from "../prefs";

const sample = new Date(2026, 11, 1, 15, 8).getTime();

export function GeneralPage() {
  return (
    <View testID="settings-page-general">
      <SettingsHeader title={t("settings.page.general")} />
      <SettingGroup label={t("settings.group.preferences")}>
        <SettingRow title={t("settings.language")} description={t("settings.languageHint")}>
          <Select
            testID="setting-locale"
            label={t("settings.language")}
            value={localeChoice()}
            options={[
              { value: "en", label: t("language.en") },
              { value: "zh-CN", label: t("language.zh") },
              { value: "system", label: t("language.system") },
            ]}
            onChange={(value) => chooseLocale(value as LocaleChoice)}
          />
        </SettingRow>
        <SettingRow title={t("settings.theme")} description={t("settings.themeHint")}>
          <Segmented
            testID="setting-theme"
            label={t("settings.theme")}
            value={themeChoice()}
            options={[
              { value: "system", label: t("theme.system"), testID: "theme-system" },
              { value: "light", label: t("theme.light"), testID: "theme-light" },
              { value: "dark", label: t("theme.dark"), testID: "theme-dark" },
            ]}
            onChange={(value) => chooseTheme(value as ThemeChoice)}
          />
        </SettingRow>
        <SettingRow title={t("settings.timeFormat")} description={t("settings.timeFormatHint")}>
          <Select
            testID="setting-time-format"
            label={t("settings.timeFormat")}
            value={prefs().timeFormat}
            options={[
              { value: "relative", label: t("settings.timeRelative") },
              { value: "12h", label: t("settings.time12", { sample: formatClock(sample, "12h", sample) }) },
              { value: "24h", label: t("settings.time24", { sample: formatClock(sample, "24h", sample) }) },
            ]}
            onChange={(value) => setPref("timeFormat", value as TimeFormat)}
          />
        </SettingRow>
      </SettingGroup>
      <SettingGroup label={t("settings.group.notifications")}>
        <SettingRow title={t("settings.notifyApproval")} description={t("settings.notifyApprovalHint")}>
          <Switch
            testID="setting-notify-approval"
            label={t("settings.notifyApproval")}
            checked={prefs().notifyApproval}
            onChange={(checked) => setPref("notifyApproval", checked)}
          />
        </SettingRow>
        <SettingRow title={t("settings.notifyDone")} description={t("settings.notifyDoneHint")}>
          <Switch
            testID="setting-notify-done"
            label={t("settings.notifyDone")}
            checked={prefs().notifyDone}
            onChange={(checked) => setPref("notifyDone", checked)}
          />
        </SettingRow>
      </SettingGroup>
      <SettingGroup label={t("settings.group.confirmations")}>
        <SettingRow title={t("settings.confirmArchive")} description={t("settings.confirmArchiveHint")}>
          <Switch
            testID="setting-confirm-archive"
            label={t("settings.confirmArchive")}
            checked={prefs().confirmArchive}
            onChange={(checked) => setPref("confirmArchive", checked)}
          />
        </SettingRow>
        <SettingRow title={t("settings.confirmDelete")} description={t("settings.confirmDeleteHint")}>
          <Switch
            testID="setting-confirm-delete"
            label={t("settings.confirmDelete")}
            checked={prefs().confirmDelete}
            onChange={(checked) => setPref("confirmDelete", checked)}
          />
        </SettingRow>
      </SettingGroup>
    </View>
  );
}
