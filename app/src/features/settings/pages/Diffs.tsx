import { View } from "nsh";
import { t } from "nsh/i18n";
import { diffPrefs, setDiffPrefs } from "../../../shared/diffPrefs";
import type { DiffLayout } from "../../../store/types";
import { SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { SegmentedRow, settingText, SwitchRow, type SettingEntry } from "../rows";

export const diffSettingsPage = settingText("settings.page.diffs", { keywords: ["Git", "PR"] });

const rows = {
  layout: settingText("settings.diffs.layout", { aliases: ["diff.stacked", "diff.split"] }),
  filesCollapsed: settingText("settings.diffs.files", { aliases: ["diff.collapseAll", "diff.expandAll"] }),
  ignoreWhitespace: settingText("settings.diffs.ignoreWhitespace", { aliases: ["diff.ignoreWhitespace"] }),
  wrapLines: settingText("settings.diffs.wrapLines", { aliases: ["diff.wrap"] }),
  proactivePanels: settingText("settings.diffs.proactivePanels", { keywords: ["PR"] }),
  pullRequestLinksOpenInApp: settingText("settings.diffs.pullRequestLinks", { keywords: ["GitHub", "PR"] }),
};

export const diffSettingsRows = () => Object.values(rows);

type SwitchKey = "ignoreWhitespace" | "wrapLines" | "proactivePanels" | "pullRequestLinksOpenInApp";

function DiffSwitch(props: { field: SwitchKey; entry: SettingEntry; description?: string; testID: string }) {
  return (
    <SwitchRow entry={props.entry} testID={props.testID} description={props.description} checked={diffPrefs()[props.field]}
      save={(value) => setDiffPrefs({ [props.field]: value })} />
  );
}

export function DiffsPage() {
  return (
    <View testID="settings-page-diffs">
      <SettingsHeader title={diffSettingsPage.label()} />
      <SettingGroup label={t("settings.diffs.group")}>
        <SegmentedRow<DiffLayout>
          entry={rows.layout}
          testID="setting-diff-layout"
          value={diffPrefs().layout}
          options={[
            { value: "stacked", label: t("diff.stacked") },
            { value: "split", label: t("diff.split") },
          ]}
          save={(layout) => setDiffPrefs({ layout })}
        />
        <SegmentedRow
          entry={rows.filesCollapsed}
          testID="setting-diff-file-state"
          description={diffPrefs().filesCollapsed ? t("settings.diffs.filesHint") : undefined}
          value={diffPrefs().filesCollapsed ? "automatic" : "expanded"}
          options={[
            { value: "automatic", label: t("settings.diffs.automatic") },
            { value: "expanded", label: t("settings.diffs.expanded") },
          ]}
          save={(value) => setDiffPrefs({ filesCollapsed: value === "automatic" })}
        />
        <DiffSwitch field="ignoreWhitespace" entry={rows.ignoreWhitespace} testID="setting-diff-whitespace" />
        <DiffSwitch field="wrapLines" entry={rows.wrapLines} testID="setting-diff-wrap" />
      </SettingGroup>
      <SettingGroup label={t("settings.diffs.pullRequests")}>
        <DiffSwitch field="proactivePanels" entry={rows.proactivePanels} description={t("settings.diffs.proactivePanelsHint")} testID="setting-proactive-panels" />
        <DiffSwitch field="pullRequestLinksOpenInApp" entry={rows.pullRequestLinksOpenInApp} testID="setting-pr-links-in-app" />
      </SettingGroup>
    </View>
  );
}
