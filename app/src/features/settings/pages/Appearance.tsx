import { computed, linkedSignal, View } from "nsh";
import { t } from "nsh/i18n";
import { persist } from "../../../shared/feedback";
import { diffPrefs, setDiffPrefs } from "../../../shared/diffPrefs";
import type { DiffColorScheme } from "../../../store/types";
import {
  chatColumn, chatWidth, chooseTheme, codeFont, codeMetrics, codeSize, codeSizes, themeChoice, type ChatWidth, type ThemeChoice, themeColors } from "../../../ui/appearance";
import { corner } from "../../../ui/control";
import { isNarrow } from "../../../ui/layout";
import { diffColors, PatchView } from "../../../ui/PatchView";
import { Pressable } from "../../../ui/Pressable";
import type { SegmentedOption } from "../../../ui/Segmented";
import type { SelectOption } from "../../../ui/Select";
import { SettingCard, SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { bubbleFrame, settingCell } from "../../../ui/styles";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { Row, SegmentedRow, SelectRow, settingText } from "../rows";

const rows = {
  theme: settingText("settings.theme", { aliases: ["theme.light", "theme.dark", "theme.system"] }),
  colors: settingText("settings.diffs.colors", { keywords: ["Git", "Diff"] }),
  width: settingText("settings.chatWidth", { keywords: ["column", "reading"] }),
  font: settingText("settings.codeFont", { keywords: ["monospace", "SF Mono", "Menlo", "JetBrains Mono"] }),
  size: settingText("settings.codeSize", { keywords: ["font size"] }),
};

export const appearanceRows = () => Object.values(rows);

const themes: { value: ThemeChoice; label: () => string; looks: ("light" | "dark")[] }[] = [
  { value: "light", label: () => t("theme.light"), looks: ["light"] },
  { value: "dark", label: () => t("theme.dark"), looks: ["dark"] },
  { value: "system", label: () => t("theme.system"), looks: ["light", "dark"] },
];

function Stroke(props: { color: string; class: string }) {
  return <View class={`h-0.75 rounded-full ${props.class}`} style={{ backgroundColor: props.color }} />;
}

function Miniature(props: { look: "light" | "dark" }) {
  const look = () => themeColors[props.look];
  return (
    <View class="h-full flex-1 flex-row" style={{ backgroundColor: look().background }}>
      <View class="h-full w-1/3 gap-1 p-1" style={{ backgroundColor: look().sidebar }}>
        <Stroke color={look()["line-2"]} class="w-full" />
        <Stroke color={look()["line-2"]} class="w-2/3" />
        <Stroke color={look()["line-2"]} class="w-full" />
      </View>
      <View class="flex-1 gap-1 p-1.5">
        <Stroke color={look()["fg-4"]} class="w-4/5" />
        <Stroke color={look()["line-2"]} class="w-1/2" />
      </View>
    </View>
  );
}

function ThemeCards() {
  return (
    <View class="flex-row gap-3" testID="setting-theme">
      <Each of={themes} key={(theme) => theme.value}>
        {(theme) => {
          const chosen = () => themeChoice() === theme().value;
          return (
            <Pressable shape="card" testID={`theme-${theme().value}`} label={theme().label()} selected={chosen()} onPress={() => persist(chooseTheme(theme().value))}>
              <View class="items-center gap-1.5 p-1">
                <View class={`h-12 w-19 flex-row overflow-hidden border ${corner.row}`}
                  classList={{ "border-ink": chosen(), "border-line-2": !chosen() }}>
                  <Each of={theme().looks}>{(look) => <Miniature look={look()} />}</Each>
                </View>
                <Txt size="small" tone={chosen() ? "1" : "3"}>{theme().label()}</Txt>
              </View>
            </Pressable>
          );
        }}
      </Each>
    </View>
  );
}

function Swatches(props: { scheme: DiffColorScheme }) {
  return (
    <View class="flex-row gap-1">
      <View class={`size-2 rounded-full ${diffColors[props.scheme].removed.indicator}`} />
      <View class={`size-2 rounded-full ${diffColors[props.scheme].added.indicator}`} />
    </View>
  );
}

const colorSchemes = (): SegmentedOption<DiffColorScheme>[] => [
  { value: "redGreen", label: t("settings.diffs.redGreen"), mark: () => <Swatches scheme="redGreen" /> },
  { value: "blueOrange", label: t("settings.diffs.blueOrange"), mark: () => <Swatches scheme="blueOrange" /> },
];

const systemFont = "";
const otherFont = "other";
const knownFonts = ["Menlo", "JetBrains Mono", "Fira Code", "Cascadia Code", "IBM Plex Mono", "Source Code Pro"];

function CodeFont() {
  const mode = linkedSignal<"preset" | "custom" | "editing">(() =>
    codeFont() === systemFont || knownFonts.includes(codeFont()) ? "preset" : "custom");
  const named = computed(() => mode() !== "preset");
  const options = (): SelectOption[] => [
    { value: systemFont, label: t("settings.codeFont.system") },
    ...knownFonts.map((name) => ({ value: name, label: name })),
    { value: otherFont, label: t("settings.codeFont.other") },
  ];
  return (
    <SelectRow
      entry={rows.font}
      description={t("settings.codeFontHint")}
      testID="setting-code-font"
      value={mode() === "preset" ? codeFont() : otherFont}
      options={options()}
      save={async (next) => {
        mode.set(next === otherFont ? "editing" : "preset");
        if (next !== otherFont) await codeFont.set(next);
      }}
      body={named() ? (
        <TextField testID="setting-code-font-name" width="full" label={t("settings.codeFont.name")} placeholder={t("settings.codeFont.name")}
          value={codeFont()} autoFocus={mode() === "editing"} onCommit={(name) => persist(codeFont.set(name.trim()))} />
      ) : undefined}
    />
  );
}

const sizes = Array.from({ length: codeSizes.most - codeSizes.least + 1 }, (_, index) => codeSizes.least + index);

const samplePatch = `diff --git a/search.ts b/search.ts
--- a/search.ts
+++ b/search.ts
@@ -1,3 +1,3 @@
 export function find(query: string) {
-  return items.filter((item) => item.name.includes(query));
+  return items.filter((item) => matches(item.name, query));
 }
`;
const sampleRows = 4;
const sampleHeader = 36;

function Preview() {
  return (
    <SettingCard>
      <View class={`items-center py-4 ${settingCell}`} testID="appearance-preview">
        <View class="w-full gap-3" style={{ maxWidth: Math.round(chatColumn() * 0.72) }}>
          <View class={`self-end ${bubbleFrame}`}><Txt>{t("settings.preview.question")}</Txt></View>
          <Txt>{t("settings.preview.answer")}</Txt>
          <View class={`overflow-hidden border border-line-1 bg-background ${corner.box}`} style={{ height: codeMetrics(12, 20).lineHeight * (sampleRows + 1) + sampleHeader }}>
            <PatchView patch={samplePatch} layout="unified" softWrap={false} colorScheme={diffPrefs().colorScheme} renderFileHeader={(file) => (
              <View class="flex-row items-center px-3" style={{ height: sampleHeader }}><Txt size="small" tone="2">{file.path}</Txt></View>
            )} />
          </View>
        </View>
      </View>
    </SettingCard>
  );
}

export function AppearancePage() {
  return (
    <View testID="settings-page-appearance">
      <SettingsHeader title={t("settings.page.appearance")} />
      <SettingGroup>
        <Row entry={rows.theme} body={isNarrow() ? <ThemeCards /> : undefined}>
          {isNarrow() ? undefined : <ThemeCards />}
        </Row>
        <SegmentedRow entry={rows.colors} testID="setting-diff-colors" value={diffPrefs().colorScheme} options={colorSchemes()}
          save={(colorScheme) => setDiffPrefs({ colorScheme })} />
      </SettingGroup>
      <SettingGroup label={t("settings.group.reading")}>
        <SegmentedRow<ChatWidth>
          entry={rows.width}
          testID="setting-chat-width"
          value={chatWidth()}
          options={[
            { value: "narrow", label: t("settings.chatWidth.narrow") },
            { value: "default", label: t("settings.chatWidth.default") },
            { value: "wide", label: t("settings.chatWidth.wide") },
          ]}
          save={chatWidth.set}
        />
        <CodeFont />
        <SelectRow
          entry={rows.size}
          testID="setting-code-size"
          value={String(codeSize())}
          options={sizes.map((size) => ({ value: String(size), label: t("settings.codeSize.value", { size }) }))}
          save={(size) => codeSize.set(Number(size))}
        />
      </SettingGroup>
      <SettingGroup label={t("settings.preview")}><Preview /></SettingGroup>
    </View>
  );
}
