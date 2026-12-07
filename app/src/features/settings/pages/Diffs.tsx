import { View } from "nsh";
import { t } from "nsh/i18n";
import { localOnline, settings } from "../../../store/session";
import { saveDiffSettings } from "../../../store/settings";
import type { DiffSettingsView } from "../../../store/types";
import { SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { SelectRow, settingText, SwitchRow, type SettingEntry } from "../rows";

export const diffSettingsPage = settingText("settings.page.diffs", { keywords: ["Git", "PR"] });

const rows = {
  layout: settingText("settings.diffs.layout", { aliases: ["diff.stacked", "diff.split"] }),
  ignoreWhitespace: settingText("settings.diffs.ignoreWhitespace", { aliases: ["diff.ignoreWhitespace"] }),
  filesCollapsed: settingText("settings.diffs.filesCollapsed", { aliases: ["diff.collapseAll", "diff.expandAll"] }),
  wrapLines: settingText("settings.diffs.wrapLines", { aliases: ["diff.wrap"] }),
  proactivePanels: settingText("settings.diffs.proactivePanels", { keywords: ["PR"] }),
  pullRequestLinksOpenInApp: settingText("settings.diffs.pullRequestLinks", { keywords: ["GitHub", "PR"] }),
};

export const diffSettingsRows = () => Object.values(rows);

function reset<K extends keyof DiffSettingsView>(key: K) {
  return {
    visible: settings().diff[key] !== settings().diffDefaults[key],
    disabled: !localOnline(),
    save: () => saveDiffSettings({ [key]: settings().diffDefaults[key] }),
  };
}

type SwitchKey = "ignoreWhitespace" | "wrapLines" | "proactivePanels" | "pullRequestLinksOpenInApp";

function DiffSwitch(props: { field: SwitchKey; entry: SettingEntry; description: string; testID: string }) {
  return (
    <SwitchRow
      entry={props.entry}
      testID={props.testID}
      description={props.description}
      checked={settings().diff[props.field]}
      disabled={!localOnline()}
      save={(value) => saveDiffSettings({ [props.field]: value })}
      reset={reset(props.field)}
    />
  );
}

export function DiffsPage() {
  return (
    <View testID="settings-page-diffs">
      <SettingsHeader title={diffSettingsPage.label()} />
      <SettingGroup label={t("settings.diffs.group")}>
        <SelectRow
          entry={rows.layout}
          testID="setting-diff-layout"
          description={t("settings.diffs.layoutHint")}
          value={settings().diff.layout}
          options={[
            { value: "stacked", label: t("diff.stacked") },
            { value: "split", label: t("diff.split") },
          ]}
          disabled={!localOnline()}
          save={(layout) => saveDiffSettings({ layout })}
          reset={reset("layout")}
        />
        <DiffSwitch field="ignoreWhitespace" entry={rows.ignoreWhitespace} description={t("settings.diffs.ignoreWhitespaceHint")} testID="setting-diff-whitespace" />
        <SelectRow
          entry={rows.filesCollapsed}
          testID="setting-diff-file-state"
          description={t("settings.diffs.filesCollapsedHint")}
          value={settings().diff.filesCollapsed ? "collapsed" : "expanded"}
          options={[
            { value: "expanded", label: t("settings.diffs.expanded") },
            { value: "collapsed", label: t("settings.diffs.collapsed") },
          ]}
          disabled={!localOnline()}
          save={(value) => saveDiffSettings({ filesCollapsed: value === "collapsed" })}
          reset={reset("filesCollapsed")}
        />
        <DiffSwitch field="wrapLines" entry={rows.wrapLines} description={t("settings.diffs.wrapLinesHint")} testID="setting-diff-wrap" />
      </SettingGroup>
      <SettingGroup label={t("settings.diffs.pullRequests")}>
        <DiffSwitch field="proactivePanels" entry={rows.proactivePanels} description={t("settings.diffs.proactivePanelsHint")} testID="setting-proactive-panels" />
        <DiffSwitch field="pullRequestLinksOpenInApp" entry={rows.pullRequestLinksOpenInApp} description={t("settings.diffs.pullRequestLinksHint")} testID="setting-pr-links-in-app" />
      </SettingGroup>
    </View>
  );
}
