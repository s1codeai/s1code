import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { chooseLocale, localeChoice, type LocaleChoice } from "../../i18n/locale";
import { localEnvironment } from "../../store/client";
import { chooseTheme, themeChoice, type ThemeChoice } from "../../ui/appearance";
import { Dialog } from "../../ui/Dialog";
import { Glyph } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { Tab, Tabs } from "../../ui/Tabs";
import { Txt } from "../../ui/Txt";
import { setSettingsOpen, settingsOpen } from "../shell/state";
import { environmentName } from "../sidebar/Sidebar";

type Section = "appearance" | "environments";

function Choice(props: { label: string; checked: boolean; testID: string; onPress: () => void }) {
  return (
    <Pressable
      shape="row"
      highlightSelected={false}
      label={props.label}
      selected={props.checked}
      onPress={props.onPress}
      testID={props.testID}
    >
      <View class="min-h-11 flex-row items-center gap-2.5 border-b border-line-1 px-1 py-2">
        <Txt grow>{props.label}</Txt>
        <If when={props.checked}>
          <Icon name="check" size={14} tone="1" />
        </If>
      </View>
    </Pressable>
  );
}

function Heading(props: { text: string }) {
  return (
    <View class="pt-4 pb-0.5 px-1">
      <Txt size="small" tone="3">
        {props.text}
      </Txt>
    </View>
  );
}

function Appearance() {
  const languages: { value: LocaleChoice; label: () => string; id: string }[] = [
    { value: "en", label: () => t("language.en"), id: "locale-en" },
    { value: "zh-CN", label: () => t("language.zh"), id: "locale-zh" },
    { value: "system", label: () => t("language.system"), id: "locale-system" },
  ];
  const themes: { value: ThemeChoice; label: () => string; id: string }[] = [
    { value: "light", label: () => t("theme.light"), id: "theme-light" },
    { value: "dark", label: () => t("theme.dark"), id: "theme-dark" },
    { value: "system", label: () => t("theme.system"), id: "theme-system" },
  ];
  return (
    <View>
      <Heading text={t("settings.language")} />
      <Each of={languages}>
        {(option) => (
          <Choice
            testID={option().id}
            label={option().label()}
            checked={localeChoice() === option().value}
            onPress={() => chooseLocale(option().value)}
          />
        )}
      </Each>
      <Heading text={t("settings.theme")} />
      <Each of={themes}>
        {(option) => (
          <Choice
            testID={option().id}
            label={option().label()}
            checked={themeChoice() === option().value}
            onPress={() => chooseTheme(option().value)}
          />
        )}
      </Each>
    </View>
  );
}

function Environments() {
  return (
    <View class="pt-2">
      <View class="min-h-[46px] flex-row items-center gap-2.5 border-b border-line-1 px-1 py-2">
        <Glyph kind="success" />
        <View class="flex-1 gap-0.5">
          <Txt>{environmentName(localEnvironment())}</Txt>
          <Txt tone="3" lines={1}>
            {t("settings.localScene")}
          </Txt>
        </View>
      </View>
    </View>
  );
}

export function SettingsDialog() {
  const section = signal<Section>("appearance");
  return (
    <Dialog
      testID="settings-dialog"
      open={settingsOpen()}
      title={t("settings.title")}
      closeLabel={t("common.close")}
      onOpenChange={setSettingsOpen}
    >
      <Tabs label={t("settings.sections")}>
        <Tab
          testID="settings-appearance"
          label={t("settings.appearance")}
          selected={section() === "appearance"}
          onPress={() => section.set("appearance")}
        />
        <Tab
          testID="settings-environments"
          label={t("settings.environments")}
          selected={section() === "environments"}
          onPress={() => section.set("environments")}
        />
      </Tabs>
      <View class="pb-2">
        <If when={section() === "appearance"} else={<Environments />}>
          <Appearance />
        </If>
      </View>
    </Dialog>
  );
}
