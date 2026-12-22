import { View } from "nsh";
import { t } from "nsh/i18n";
import { SelectRow, settingText, SwitchRow, type SettingEntry } from "../rows";
import { chooseLocale, localeChoice } from "../../../i18n/locale";
import { SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { formatClock } from "../../../i18n/format";
import { prefs, setPref, type Prefs } from "../prefs";
import { hiddenNavigationEntries } from "../../sidebar/view";

const sample = new Date(2026, 11, 1, 15, 8).getTime();

const rows = {
  language: settingText("settings.language"),
  timeFormat: settingText("settings.timeFormat"),
  review: settingText("settings.showReview", { aliases: ["nav.review"], keywords: ["sidebar", "navigation"] }),
  confirmDelete: settingText("settings.confirmDelete"),
  notifyApproval: settingText("settings.notifyApproval", { aliases: ["settings.group.notifications"] }),
  notifyDone: settingText("settings.notifyDone", { aliases: ["settings.group.notifications"] }),
};

export const generalRows = () => Object.values(rows);

type BooleanPref = { [K in keyof Prefs]: Prefs[K] extends boolean ? K : never }[keyof Prefs];

function PrefSwitch(props: { entry: SettingEntry; hint?: string; testID: string; pref: BooleanPref }) {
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
  const reviewShown = () => !hiddenNavigationEntries().includes("review");
  return (
    <View testID="settings-page-general">
      <SettingsHeader title={t("settings.page.general")} />
      <SettingGroup>
        <SelectRow
          entry={rows.language}
          testID="setting-locale"
          value={localeChoice()}
          options={[
            { value: "en", label: t("language.en") },
            { value: "zh-CN", label: t("language.zh") },
            { value: "system", label: t("language.system") },
          ]}
          save={chooseLocale}
        />
        <SelectRow
          entry={rows.timeFormat}
          testID="setting-time-format"
          value={prefs().timeFormat}
          options={[
            { value: "relative", label: t("settings.timeRelative") },
            { value: "12h", label: t("settings.time12", { sample: formatClock(sample, "12h", sample) }) },
            { value: "24h", label: t("settings.time24", { sample: formatClock(sample, "24h", sample) }) },
          ]}
          save={(value) => setPref("timeFormat", value)}
        />
        <SwitchRow
          entry={rows.review}
          testID="setting-navigation-review"
          checked={reviewShown()}
          save={async (shown) => {
            if (shown) hiddenNavigationEntries.reset();
            else hiddenNavigationEntries.set(["review"]);
          }}
        />
        <PrefSwitch entry={rows.confirmDelete} testID="setting-confirm-delete" pref="confirmDelete" />
      </SettingGroup>
      <SettingGroup label={t("settings.group.notifications")}>
        <PrefSwitch entry={rows.notifyApproval} hint={t("settings.notifyApprovalHint")} testID="setting-notify-approval" pref="notifyApproval" />
        <PrefSwitch entry={rows.notifyDone} hint={t("settings.notifyDoneHint")} testID="setting-notify-done" pref="notifyDone" />
      </SettingGroup>
    </View>
  );
}
