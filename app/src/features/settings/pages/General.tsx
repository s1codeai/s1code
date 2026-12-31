import { View } from "nsh";
import { t } from "nsh/i18n";
import { SelectRow, settingText, SwitchRow, type SettingEntry } from "../rows";
import { chooseLocale, localeChoice, localeOptions } from "../../../i18n/locale";
import { SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { Button } from "../../../ui/Button";
import { task } from "../../../lib/reactive";
import { restoreClientStorage } from "../../shell/storage";
import { formatClock } from "../../../i18n/format";
import { prefs, prefsHydration, setPref, type Prefs } from "../prefs";
import { hiddenNavigationEntries, workstreamPlace } from "../../sidebar/view";

const sample = new Date(2026, 11, 1, 15, 8).getTime();

const rows = {
  language: settingText("settings.language"),
  timeFormat: settingText("settings.timeFormat"),
  review: settingText("settings.showReview", { aliases: ["nav.review"], keywords: ["sidebar", "navigation"] }),
  projectsIn: settingText("settings.projectsIn", { aliases: ["workstream.title"], keywords: ["sidebar"] }),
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
  const retry = task(() => restoreClientStorage("workspace"));
  return (
    <View testID="settings-page-general">
      <SettingsHeader title={t("settings.page.general")} />
      <If when={prefsHydration() === "failed"}>
        <SettingGroup>
          <SettingRow title={t("welcome.loadFailed")} description={t("settings.retryStorageHint")}>
            <Button variant="outline" label={t("remote.retry")} testID="settings-storage-retry" busy={retry.busy()}
              disabled={retry.busy()} onPress={() => void retry()} />
          </SettingRow>
        </SettingGroup>
      </If>
      <SettingGroup>
        <SelectRow
          entry={rows.language}
          testID="setting-locale"
          value={localeChoice()}
          options={localeOptions()}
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
          save={(shown) => hiddenNavigationEntries.update((entries) => {
            const keep = entries.filter((entry) => entry !== "review");
            return shown ? keep : [...keep, "review"];
          })}
        />
        <SelectRow
          entry={rows.projectsIn}
          testID="setting-projects-in"
          value={workstreamPlace()}
          options={[
            { value: "workspace", label: t("settings.projectsIn.workspace") },
            { value: "section", label: t("settings.projectsIn.section") },
          ]}
          save={async (place) => workstreamPlace.set(place)}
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
