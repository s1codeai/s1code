import { View } from "nsh";
import { t } from "nsh/i18n";
import { Kbd } from "../../../ui/Kbd";
import { SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { prefs } from "../prefs";

function Keys(props: { keys: string[] }) {
  return (
    <View class="flex-row gap-1">
      <Each of={props.keys}>{(keys) => <Kbd keys={keys()} />}</Each>
    </View>
  );
}

export function ShortcutsPage() {
  const send = () => (prefs().sendKey === "enter" ? "enter" : "mod+enter");
  const newline = () => (prefs().sendKey === "enter" ? "shift+enter" : "enter");
  return (
    <View testID="settings-page-shortcuts">
      <SettingsHeader title={t("settings.page.shortcuts")} description={t("settings.shortcutsHint")} />
      <SettingGroup label={t("settings.group.general")}>
        <SettingRow dense title={t("settings.key.newChat")}>
          <Keys keys={["mod+n"]} />
        </SettingRow>
        <SettingRow dense title={t("settings.key.search")}>
          <Keys keys={["mod+k"]} />
        </SettingRow>
        <SettingRow dense title={t("settings.key.settings")}>
          <Keys keys={["mod+,"]} />
        </SettingRow>
        <SettingRow dense title={t("settings.key.toggleSidebar")}>
          <Keys keys={["mod+b"]} />
        </SettingRow>
        <SettingRow dense title={t("settings.key.cycleWorkbench")}>
          <Keys keys={["mod+shift+b"]} />
        </SettingRow>
        <SettingRow dense title={t("settings.key.toggleChanges")}>
          <Keys keys={["mod+shift+d"]} />
        </SettingRow>
        <SettingRow dense title={t("settings.key.toggleFiles")}>
          <Keys keys={["mod+shift+f"]} />
        </SettingRow>
        <SettingRow dense title={t("settings.key.closePane")}>
          <Keys keys={["mod+\\"]} />
        </SettingRow>
        <SettingRow dense title={t("settings.key.back")}>
          <Keys keys={["mod+["]} />
        </SettingRow>
        <SettingRow dense title={t("settings.key.forward")}>
          <Keys keys={["mod+]"]} />
        </SettingRow>
        <SettingRow dense title={t("settings.key.close")}>
          <Keys keys={["escape"]} />
        </SettingRow>
      </SettingGroup>
      <SettingGroup label={t("settings.group.composer")}>
        <SettingRow dense title={t("settings.key.send")}>
          <Keys keys={[send()]} />
        </SettingRow>
        <SettingRow dense title={t("settings.key.newline")}>
          <Keys keys={[newline()]} />
        </SettingRow>
      </SettingGroup>
    </View>
  );
}
