import { View } from "nsh";
import { t } from "nsh/i18n";
import { keyParts } from "../../../ui/keys";
import { Kbd } from "../../../ui/Kbd";
import { SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { prefs } from "../prefs";
import { Row, settingText, type SettingEntry } from "../rows";
import { sendShortcuts, shortcuts } from "../../../shared/shortcuts";

function Keys(props: { keys: string[] }) {
  return (
    <View class="flex-row gap-1">
      <Each of={props.keys}>{(keys) => <Kbd keys={keys()} />}</Each>
    </View>
  );
}

const send = () => sendShortcuts[prefs().sendKey];
const newline = () => (prefs().sendKey === "enter" ? "shift+enter" : "enter");

type Shortcut = [SettingEntry, string | (() => string)];

const groups: { title: () => string; shortcuts: Shortcut[] }[] = [
  {
    title: () => t("settings.group.general"),
    shortcuts: [
      [settingText("settings.key.newChat"), shortcuts.newChat],
      [settingText("settings.key.search"), shortcuts.search],
      [settingText("settings.key.settings"), shortcuts.settings],
      [settingText("settings.key.toggleSidebar"), shortcuts.toggleSidebar],
      [settingText("settings.key.back"), shortcuts.back],
      [settingText("settings.key.forward"), shortcuts.forward],
      [settingText("settings.key.close"), shortcuts.close],
    ],
  },
  {
    title: () => t("settings.group.workbench"),
    shortcuts: [
      [settingText("settings.key.workbenchPanel"), shortcuts.workbench],
      [settingText("settings.key.detailsCard"), shortcuts.details],
      [settingText("settings.key.maximizePanel"), shortcuts.maximize],
      [settingText("settings.key.toggleChanges"), shortcuts.changes],
      [settingText("settings.key.toggleFiles"), shortcuts.files],
      [settingText("settings.key.toggleTerminal"), shortcuts.terminal],
      [settingText("settings.key.newSideChat"), shortcuts.sideChat],
      [settingText("settings.key.closePane"), shortcuts.closePane],
      [settingText("settings.key.reopenPane"), shortcuts.reopenPane],
    ],
  },
  {
    title: () => t("settings.diffs.group"),
    shortcuts: [
      [settingText("diff.refresh"), shortcuts.refreshDiff],
      [settingText("diff.stacked"), shortcuts.diffStacked],
      [settingText("diff.split"), shortcuts.diffSplit],
      [settingText("diff.wrap"), shortcuts.diffWrap],
      [settingText("diff.ignoreWhitespace"), shortcuts.diffWhitespace],
      [settingText("settings.key.diffCollapse"), shortcuts.diffCollapse],
      [settingText("settings.key.diffTree"), shortcuts.diffTree],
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
