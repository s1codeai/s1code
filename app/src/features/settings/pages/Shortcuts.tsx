import { View } from "nsh";
import { t } from "nsh/i18n";
import { keyParts } from "../../../ui/keys";
import { Kbd } from "../../../ui/Kbd";
import { SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { prefs } from "../prefs";
import { Row, settingText, type SettingEntry } from "../rows";

function Keys(props: { keys: string[] }) {
  return (
    <View class="flex-row gap-1">
      <Each of={props.keys}>{(keys) => <Kbd keys={keys()} />}</Each>
    </View>
  );
}

const send = () => (prefs().sendKey === "enter" ? "enter" : "mod+enter");
const newline = () => (prefs().sendKey === "enter" ? "shift+enter" : "enter");

type Shortcut = [SettingEntry, string | (() => string)];

const groups: { title: () => string; shortcuts: Shortcut[] }[] = [
  {
    title: () => t("settings.group.general"),
    shortcuts: [
      [settingText("settings.key.newChat"), "mod+n"],
      [settingText("settings.key.search"), "mod+k"],
      [settingText("settings.key.settings"), "mod+,"],
      [settingText("settings.key.toggleSidebar"), "mod+b"],
      [settingText("settings.key.back"), "mod+["],
      [settingText("settings.key.forward"), "mod+]"],
      [settingText("settings.key.close"), "escape"],
    ],
  },
  {
    title: () => t("settings.group.workbench"),
    shortcuts: [
      [settingText("settings.key.workbenchPanel"), "mod+alt+b"],
      [settingText("settings.key.detailsCard"), "mod+shift+b"],
      [settingText("settings.key.maximizePanel"), "mod+alt+e"],
      [settingText("settings.key.toggleChanges"), "mod+shift+d"],
      [settingText("settings.key.toggleFiles"), "mod+shift+f"],
      [settingText("settings.key.toggleTerminal"), "mod+j"],
      [settingText("settings.key.newSideChat"), "mod+shift+s"],
      [settingText("settings.key.closePane"), "mod+w"],
      [settingText("settings.key.reopenPane"), "mod+shift+t"],
    ],
  },
  {
    title: () => t("settings.group.composer"),
    shortcuts: [
      [settingText("settings.key.send"), send],
      [settingText("settings.key.newline"), newline],
    ],
  },
];

const chord = (keys: string | (() => string)) => typeof keys === "string" ? keys : keys();

function shortcutEntry([entry, keys]: Shortcut): SettingEntry {
  const keystroke = chord(keys);
  const parts = keyParts(keystroke);
  return { ...entry, terms: (locale) => [...entry.terms(locale), keystroke, parts.join(""), parts.join("+")] };
}

export const shortcutsRows = () => groups.flatMap((group) => group.shortcuts.map(shortcutEntry));

export function ShortcutsPage() {
  return (
    <View testID="settings-page-shortcuts">
      <SettingsHeader title={t("settings.page.shortcuts")} description={t("settings.shortcutsHint")} />
      <Each of={groups}>
        {(group) => (
          <SettingGroup label={group().title()}>
            <Each of={group().shortcuts}>
              {(shortcut) => (
                <Row dense entry={shortcutEntry(shortcut())}>
                  <Keys keys={[chord(shortcut()[1])]} />
                </Row>
              )}
            </Each>
          </SettingGroup>
        )}
      </Each>
    </View>
  );
}
