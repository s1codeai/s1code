import { View } from "nsh";
import { t } from "nsh/i18n";
import { Row, settingText } from "../rows";
import { chooseLocale, localeChoice, type LocaleChoice } from "../../../i18n/locale";
import { chooseTheme, themeChoice, type ThemeChoice } from "../../../ui/appearance";
import { Segmented } from "../../../ui/Segmented";
import { Select } from "../../../ui/Select";
import { SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { Switch } from "../../../ui/Switch";
import { formatClock } from "../../../i18n/format";
import { saveSetting } from "../save";
import { prefs, setPref, type TimeFormat } from "../prefs";

const sample = new Date(2026, 11, 1, 15, 8).getTime();

const rows = {
  language: settingText("settings.language"),
  theme: settingText("settings.theme"),
  timeFormat: settingText("settings.timeFormat"),
  notifyApproval: settingText("settings.notifyApproval"),
  notifyDone: settingText("settings.notifyDone"),
  confirmArchive: settingText("settings.confirmArchive"),
  confirmDelete: settingText("settings.confirmDelete"),
};

export const generalRows = () => Object.values(rows);

export function GeneralPage() {
  return (
    <View testID="settings-page-general">
      <SettingsHeader title={t("settings.page.general")} />
      <SettingGroup label={t("settings.group.preferences")}>
        <Row entry={rows.language} description={t("settings.languageHint")}>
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
        </Row>
        <Row entry={rows.theme} description={t("settings.themeHint")}>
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
        </Row>
        <Row entry={rows.timeFormat} description={t("settings.timeFormatHint")}>
          <Select
            testID="setting-time-format"
            label={t("settings.timeFormat")}
            value={prefs().timeFormat}
            options={[
              { value: "relative", label: t("settings.timeRelative") },
              { value: "12h", label: t("settings.time12", { sample: formatClock(sample, "12h", sample) }) },
              { value: "24h", label: t("settings.time24", { sample: formatClock(sample, "24h", sample) }) },
            ]}
            onChange={(value) => saveSetting(setPref("timeFormat", value as TimeFormat))}
          />
        </Row>
      </SettingGroup>
      <SettingGroup label={t("settings.group.notifications")}>
        <Row entry={rows.notifyApproval} description={t("settings.notifyApprovalHint")}>
          <Switch
            testID="setting-notify-approval"
            label={t("settings.notifyApproval")}
            checked={prefs().notifyApproval}
            onChange={(checked) => saveSetting(setPref("notifyApproval", checked))}
          />
        </Row>
        <Row entry={rows.notifyDone} description={t("settings.notifyDoneHint")}>
          <Switch
            testID="setting-notify-done"
            label={t("settings.notifyDone")}
            checked={prefs().notifyDone}
            onChange={(checked) => saveSetting(setPref("notifyDone", checked))}
          />
        </Row>
      </SettingGroup>
      <SettingGroup label={t("settings.group.confirmations")}>
        <Row entry={rows.confirmArchive} description={t("settings.confirmArchiveHint")}>
          <Switch
            testID="setting-confirm-archive"
            label={t("settings.confirmArchive")}
            checked={prefs().confirmArchive}
            onChange={(checked) => saveSetting(setPref("confirmArchive", checked))}
          />
        </Row>
        <Row entry={rows.confirmDelete} description={t("settings.confirmDeleteHint")}>
          <Switch
            testID="setting-confirm-delete"
            label={t("settings.confirmDelete")}
            checked={prefs().confirmDelete}
            onChange={(checked) => saveSetting(setPref("confirmDelete", checked))}
          />
        </Row>
      </SettingGroup>
    </View>
  );
}
