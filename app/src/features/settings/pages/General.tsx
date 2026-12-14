import { View } from "nsh";
import { t } from "nsh/i18n";
import { Row, SelectRow, settingText, SwitchRow, type SettingEntry } from "../rows";
import { chooseLocale, localeChoice } from "../../../i18n/locale";
import { chooseTheme, themeChoice } from "../../../ui/appearance";
import { Segmented } from "../../../ui/Segmented";
import { Menu, MenuItem } from "../../../ui/Menu";
import { SelectTrigger } from "../../../ui/Select";
import { SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { formatClock } from "../../../i18n/format";
import { persist } from "../../../shared/feedback";
import { prefs, setPref, type Prefs } from "../prefs";
import { hiddenNavigationEntries } from "../../sidebar/view";

const sample = new Date(2026, 11, 1, 15, 8).getTime();

const rows = {
  language: settingText("settings.language"),
  theme: settingText("settings.theme"),
  timeFormat: settingText("settings.timeFormat"),
  navigationEntries: settingText("settings.navigationEntries"),
  notifyApproval: settingText("settings.notifyApproval"),
  notifyDone: settingText("settings.notifyDone"),
  confirmArchive: settingText("settings.confirmArchive"),
  confirmDelete: settingText("settings.confirmDelete"),
};

export const generalRows = () => Object.values(rows);

type BooleanPref = { [K in keyof Prefs]: Prefs[K] extends boolean ? K : never }[keyof Prefs];

function PrefSwitch(props: { entry: SettingEntry; hint: string; testID: string; pref: BooleanPref }) {
  return (
    <SwitchRow
      entry={props.entry}
      description={props.hint}
      testID={props.testID}
      checked={prefs()[props.pref]}
      save={(checked) => setPref(props.pref, checked)}
    />
  );
}

export function GeneralPage() {
  return (
    <View testID="settings-page-general">
      <SettingsHeader title={t("settings.page.general")} />
      <SettingGroup label={t("settings.group.preferences")}>
        <SelectRow
          entry={rows.language}
          description={t("settings.languageHint")}
          testID="setting-locale"
          value={localeChoice()}
          options={[
            { value: "en", label: t("language.en") },
            { value: "zh-CN", label: t("language.zh") },
            { value: "system", label: t("language.system") },
          ]}
          save={chooseLocale}
        />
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
            onChange={(choice) => persist(chooseTheme(choice))}
          />
        </Row>
        <SelectRow
          entry={rows.timeFormat}
          description={t("settings.timeFormatHint")}
          testID="setting-time-format"
          value={prefs().timeFormat}
          options={[
            { value: "relative", label: t("settings.timeRelative") },
            { value: "12h", label: t("settings.time12", { sample: formatClock(sample, "12h", sample) }) },
            { value: "24h", label: t("settings.time24", { sample: formatClock(sample, "24h", sample) }) },
          ]}
          save={(value) => setPref("timeFormat", value)}
        />
        <Row entry={rows.navigationEntries} description={t("settings.navigationEntriesHint")}>
          <Menu label={t("settings.navigationEntries")} width="narrow" align="end"
            trigger={<SelectTrigger text={t("settings.navigationEntriesCount", { count: hiddenNavigationEntries().includes("review") ? 0 : 1 })}
              testID="setting-navigation-entries" />}>
            <MenuItem label={t("nav.review")} icon="check-circle" checkable checked={!hiddenNavigationEntries().includes("review")}
              testID="setting-navigation-review" onSelect={() => {
                if (hiddenNavigationEntries().includes("review")) hiddenNavigationEntries.reset();
                else hiddenNavigationEntries.set(["review"]);
              }} />
          </Menu>
        </Row>
      </SettingGroup>
      <SettingGroup label={t("settings.group.notifications")}>
        <PrefSwitch entry={rows.notifyApproval} hint={t("settings.notifyApprovalHint")} testID="setting-notify-approval" pref="notifyApproval" />
        <PrefSwitch entry={rows.notifyDone} hint={t("settings.notifyDoneHint")} testID="setting-notify-done" pref="notifyDone" />
      </SettingGroup>
      <SettingGroup label={t("settings.group.confirmations")}>
        <PrefSwitch entry={rows.confirmArchive} hint={t("settings.confirmArchiveHint")} testID="setting-confirm-archive" pref="confirmArchive" />
        <PrefSwitch entry={rows.confirmDelete} hint={t("settings.confirmDeleteHint")} testID="setting-confirm-delete" pref="confirmDelete" />
      </SettingGroup>
    </View>
  );
}
