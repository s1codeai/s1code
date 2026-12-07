import { View } from "nsh";
import { t } from "nsh/i18n";
import { persist } from "../../../shared/feedback";
import { pickerSelection } from "../../../store/models";
import { agents, isLive, settings } from "../../../store/session";
import { updateSettings } from "../../../store/settings";
import type { ModelSelectionView, SourceControlWritingStyleMode } from "../../../store/types";
import { SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { Select } from "../../../ui/Select";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { ModelPicker } from "../../composer/ModelPicker";
import { Row, settingText, type SettingEntry } from "../rows";

const style = settingText("settings.commit.style", {
  aliases: ["settings.commit.repository", "settings.commit.conventional", "settings.commit.custom"],
});
const writerModel = settingText("settings.commit.writerModel");
const textModel = settingText("settings.commit.textModel");
export const sourceControlRows = () => [style, writerModel, textModel];

const wireModes: Record<SourceControlWritingStyleMode, string> = {
  repoConventions: "repo_conventions",
  conventionalCommits: "conventional_commits",
  custom: "custom",
};

const textProviders = () => agents().filter((agent) => !!agent.textModel);

const resolveTextModel: typeof pickerSelection = (agentId, modelId, current) => {
  const selection = pickerSelection(agentId, modelId, current);
  const defaultModel = textProviders().find((agent) => agent.agentId === agentId)?.textModel;
  return { ...selection, modelId: selection.modelId || defaultModel || "" };
};

function TextModelRow(props: {
  entry: SettingEntry;
  description: string;
  testID: string;
  field: "source_control_writer_model_selection" | "text_generation_model_selection";
  selection?: ModelSelectionView | null;
  fallback: string;
}) {
  const first = () => textProviders().find((agent) => agent.enabled && agent.available);
  const active = () => textProviders().find((agent) => agent.agentId === props.selection?.agentId && agent.enabled && agent.available);
  const seed = () => {
    if (active()) return props.selection ?? undefined;
    const agent = first();
    return agent && resolveTextModel(agent.agentId, agent.textModel ?? undefined);
  };
  const available = () => !!first() && isLive();
  const save = (selection?: ModelSelectionView) => updateSettings({
    [props.field]: selection ? {
      agent_id: selection.agentId,
      model_id: selection.modelId,
      effort: selection.effort || undefined,
    } : null,
  });
  return (
    <Row
      entry={props.entry}
      description={props.description}
      reset={{ visible: !!props.selection, disabled: !isLive(), save: () => save() }}
    >
      <If when={available()} else={<Txt size="small" tone="3">{props.selection?.modelId ?? props.fallback}</Txt>}>
        <ModelPicker
          catalog={textProviders()}
          testID={props.testID}
          agentTestID={`${props.testID}-provider`}
          selection={seed()}
          resolveSelection={resolveTextModel}
          triggerLabel={active() ? undefined : props.selection?.modelId ?? props.fallback}
          onChoose={(selection) => {
            if (!selection.modelId) return;
            persist(save(selection));
          }}
        />
      </If>
    </Row>
  );
}

export function SourceControlPage() {
  const mode = () => settings().sourceControlWritingMode;
  const instructions = () => settings().sourceControlCustomInstructions;
  const descriptions: Record<SourceControlWritingStyleMode, () => string> = {
    repoConventions: () => t("settings.commit.repositoryHint"),
    conventionalCommits: () => t("settings.commit.conventionalHint"),
    custom: () => t("settings.commit.customHint"),
  };
  return (
    <View testID="settings-page-source-control">
      <SettingsHeader title={t("settings.page.sourceControl")} />
      <SettingGroup label={t("settings.commit.group")}>
        <Row
          entry={style}
          description={descriptions[mode()]()}
          reset={{
            visible: mode() !== "repoConventions" || !!instructions(),
            disabled: !isLive(),
            save: () => updateSettings({ source_control_writing_style: { mode: "repo_conventions", custom_instructions: "" } }),
          }}
          body={
            <If when={mode() === "custom"}>
              <TextField
                testID="setting-commit-custom-instructions"
                width="full"
                multiline
                label={t("settings.commit.custom")}
                placeholder={t("settings.commit.customPlaceholder")}
                value={instructions()}
                disabled={!isLive()}
                onCommit={(value) => persist(updateSettings({ source_control_writing_style: { custom_instructions: value } }))}
              />
            </If>
          }
        >
          <Select<SourceControlWritingStyleMode>
            testID="setting-commit-style"
            label={style.label()}
            value={mode()}
            disabled={!isLive()}
            options={[
              { value: "repoConventions", label: t("settings.commit.repository") },
              { value: "conventionalCommits", label: t("settings.commit.conventional") },
              { value: "custom", label: t("settings.commit.custom") },
            ]}
            onChange={(value) => persist(updateSettings({ source_control_writing_style: { mode: wireModes[value] } }))}
          />
        </Row>
        <TextModelRow
          entry={writerModel}
          description={t("settings.commit.writerModelHint")}
          testID="setting-commit-writer-model"
          field="source_control_writer_model_selection"
          selection={settings().sourceControlWriterModelSelection}
          fallback={t("settings.commit.useTextModel")}
        />
        <TextModelRow
          entry={textModel}
          description={t("settings.commit.textModelHint")}
          testID="setting-commit-text-model"
          field="text_generation_model_selection"
          selection={settings().textGenerationModelSelection}
          fallback={t("settings.commit.useAgentModel")}
        />
      </SettingGroup>
    </View>
  );
}
