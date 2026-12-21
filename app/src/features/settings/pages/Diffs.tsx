import { View } from "nsh";
import { t } from "nsh/i18n";
import { scopedSettings, settingsWritable, settingsTarget } from "../../environments/target";
import { SettingsScope } from "../SettingsScope";
import { saveDiffSettings } from "../../../store/settings";
import type { DiffColorScheme, DiffSettingsView } from "../../../store/types";
import { diffColors } from "../../../ui/PatchView";
import { SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { SelectRow, settingText, SwitchRow, type SettingEntry } from "../rows";

export const diffSettingsPage = settingText("settings.page.diffs", { keywords: ["Git", "PR"] });

const rows = {
  layout: settingText("settings.diffs.layout", { aliases: ["diff.stacked", "diff.split"] }),
  ignoreWhitespace: settingText("settings.diffs.ignoreWhitespace", { aliases: ["diff.ignoreWhitespace"] }),
  filesCollapsed: settingText("settings.diffs.filesCollapsed", { aliases: ["diff.collapseAll", "diff.expandAll"] }),
  wrapLines: settingText("settings.diffs.wrapLines", { aliases: ["diff.wrap"] }),
  colorScheme: settingText("settings.diffs.colors", { keywords: ["Git", "Diff"] }),
  proactivePanels: settingText("settings.diffs.proactivePanels", { keywords: ["PR"] }),
  pullRequestLinksOpenInApp: settingText("settings.diffs.pullRequestLinks", { keywords: ["GitHub", "PR"] }),
};

export const diffSettingsRows = () => Object.values(rows);

function reset<K extends keyof DiffSettingsView>(key: K) {
  return {
    visible: scopedSettings().diff[key] !== scopedSettings().diffDefaults[key],
    disabled: !settingsWritable(),
    save: () => saveDiffSettings(settingsTarget(), { [key]: scopedSettings().diffDefaults[key] }),
  };
}

type SwitchKey = "ignoreWhitespace" | "wrapLines" | "proactivePanels" | "pullRequestLinksOpenInApp";

function DiffSwitch(props: { field: SwitchKey; entry: SettingEntry; description: string; testID: string }) {
  return (
    <SwitchRow
      entry={props.entry}
      testID={props.testID}
      description={props.description}
      checked={scopedSettings().diff[props.field]}
      disabled={!settingsWritable()}
      save={(value) => saveDiffSettings(settingsTarget(), { [props.field]: value })}
      reset={reset(props.field)}
    />
  );
}

function DiffColorSwatches(props: { scheme: DiffColorScheme }) {
  const colors = () => diffColors[props.scheme];
  return (
    <View class="w-5 shrink-0 items-center gap-1" classList={{ "flex-row": props.scheme === "redGreen", "flex-row-reverse": props.scheme === "blueOrange" }}>
      <View class={`size-2 rounded-full ${colors().removed.indicator}`} />
      <View class={`size-2 rounded-full ${colors().added.indicator}`} />
    </View>
  );
}

export function DiffsPage() {
  return (
    <View testID="settings-page-diffs">
      <SettingsHeader title={diffSettingsPage.label()} titleTrailing={<SettingsScope />} />
      <SettingGroup label={t("settings.diffs.group")}>
        <SelectRow
          entry={rows.layout}
          testID="setting-diff-layout"
          description={t("settings.diffs.layoutHint")}
          value={scopedSettings().diff.layout}
          options={[
            { value: "stacked", label: t("diff.stacked") },
            { value: "split", label: t("diff.split") },
          ]}
          disabled={!settingsWritable()}
          save={(layout) => saveDiffSettings(settingsTarget(), { layout })}
          reset={reset("layout")}
        />
        <DiffSwitch field="ignoreWhitespace" entry={rows.ignoreWhitespace} description={t("settings.diffs.ignoreWhitespaceHint")} testID="setting-diff-whitespace" />
        <SelectRow
          entry={rows.filesCollapsed}
          testID="setting-diff-file-state"
          description={t("settings.diffs.filesCollapsedHint")}
          value={scopedSettings().diff.filesCollapsed ? "automatic" : "expanded"}
          options={[
            { value: "expanded", label: t("settings.diffs.expanded") },
            { value: "automatic", label: t("settings.diffs.automatic") },
          ]}
          disabled={!settingsWritable()}
          save={(value) => saveDiffSettings(settingsTarget(), { filesCollapsed: value === "automatic" })}
          reset={reset("filesCollapsed")}
        />
        <DiffSwitch field="wrapLines" entry={rows.wrapLines} description={t("settings.diffs.wrapLinesHint")} testID="setting-diff-wrap" />
        <SelectRow
          entry={rows.colorScheme}
          testID="setting-diff-colors"
          description={t("settings.diffs.colorsHint")}
          value={scopedSettings().diff.colorScheme}
          options={[
            { value: "redGreen", label: t("settings.diffs.redGreen"), leading: () => <DiffColorSwatches scheme="redGreen" /> },
            { value: "blueOrange", label: t("settings.diffs.blueOrange"), leading: () => <DiffColorSwatches scheme="blueOrange" /> },
          ]}
          disabled={!settingsWritable()}
          save={(colorScheme) => saveDiffSettings(settingsTarget(), { colorScheme })}
          reset={reset("colorScheme")}
        />
      </SettingGroup>
      <SettingGroup label={t("settings.diffs.pullRequests")}>
        <DiffSwitch field="proactivePanels" entry={rows.proactivePanels} description={t("settings.diffs.proactivePanelsHint")} testID="setting-proactive-panels" />
        <DiffSwitch field="pullRequestLinksOpenInApp" entry={rows.pullRequestLinksOpenInApp} description={t("settings.diffs.pullRequestLinksHint")} testID="setting-pr-links-in-app" />
      </SettingGroup>
    </View>
  );
}
