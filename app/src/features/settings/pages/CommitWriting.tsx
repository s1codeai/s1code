import { t } from "nsh/i18n";
import { persist } from "../../../shared/feedback";
import { pickerSelection, type SelectionResolver } from "../../../store/models";
import { agentsIn } from "../../../store/session";
import { scopedSettings, settingsWritable, settingsTarget } from "../../environments/target";
import { updateSettingsIn } from "../../../store/settings";
import type { ModelSelectionView, SourceControlWritingStyleMode } from "../../../store/types";
import { SettingGroup } from "../../../ui/Setting";
import { Select } from "../../../ui/Select";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { ModelPicker } from "../../composer/ModelPicker";
import { SettingDisclosure } from "../SettingDisclosure";
import { targetRow } from "../navigation";
import { Row, SwitchRow, settingText, type SettingEntry } from "../rows";

const style = settingText("settings.commit.style", {
  aliases: ["settings.commit.repository", "settings.commit.conventional", "settings.commit.custom"],
  keywords: ["commit writing", "提交写作", "pull request writing", "branch writing"],
});
const writerModel = settingText("settings.commit.writerModel");
const textModel = settingText("settings.commit.textModel");
const reviewGuides = settingText("settings.commit.reviewGuides", { keywords: ["PR guide", "pull request guide", "导览"] });
const templates = settingText("settings.commit.followPrTemplates");
export const commitWritingRows = () => [style, reviewGuides, templates, writerModel, textModel];

const wireModes: Record<SourceControlWritingStyleMode, string> = {
  repoConventions: "repo_conventions",
  conventionalCommits: "conventional_commits",
  custom: "custom",
};

const textProviders = () => agentsIn(settingsTarget()).filter((agent) => !!agent.textModel);

const resolveTextModel: SelectionResolver = (agentId, modelId, current) => {
  const selection = pickerSelection(settingsTarget(), agentId, modelId, current);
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
  const available = () => !!first() && settingsWritable();
  const save = (selection?: ModelSelectionView) => updateSettingsIn(settingsTarget(), {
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
      reset={{ visible: !!props.selection, disabled: !settingsWritable(), save: () => save() }}
    >
      <If when={available()} else={<Txt size="small" tone="3">{props.selection?.modelId ?? props.fallback}</Txt>}>
        <ModelPicker
          envId={settingsTarget()}
          catalog={textProviders()}
          testID={props.testID}
          agentTestID={`${props.testID}-provider`}
          selection={seed()}
          resolveSelection={resolveTextModel}
          triggerLabel={active() ? undefined : props.selection?.modelId ?? props.fallback}
          onChoose={(selection) => {
            if (!selection.modelId) return;
            return persist(save(selection));
          }}
        />
      </If>
    </Row>
  );
}

export function CommitWriting() {
  const mode = () => scopedSettings().sourceControlWritingMode;
  const instructions = () => scopedSettings().sourceControlCustomInstructions;
  const descriptions: Record<SourceControlWritingStyleMode, () => string> = {
    repoConventions: () => t("settings.commit.repositoryHint"),
    conventionalCommits: () => t("settings.commit.conventionalHint"),
    custom: () => t("settings.commit.customHint"),
  };
  return (
    <SettingGroup label={t("settings.commit.group")}>
      <Row
        entry={style}
        description={descriptions[mode()]()}
        reset={{
          visible: mode() !== "repoConventions" || !!instructions(),
          disabled: !settingsWritable(),
          save: () => updateSettingsIn(settingsTarget(), { source_control_writing_style: { mode: "repo_conventions", custom_instructions: "" } }),
        }}
        body={mode() === "custom" ? (
          <TextField
            testID="setting-commit-custom-instructions"
            width="full"
            multiline
            label={t("settings.commit.custom")}
            placeholder={t("settings.commit.customPlaceholder")}
            value={instructions()}
            disabled={!settingsWritable()}
            onCommit={(value) => persist(updateSettingsIn(settingsTarget(), { source_control_writing_style: { custom_instructions: value } }))}
          />
        ) : undefined}
      >
        <Select<SourceControlWritingStyleMode>
          testID="setting-commit-style"
          label={style.label()}
          value={mode()}
          disabled={!settingsWritable()}
          options={[
            { value: "repoConventions", label: t("settings.commit.repository") },
            { value: "conventionalCommits", label: t("settings.commit.conventional") },
            { value: "custom", label: t("settings.commit.custom") },
          ]}
          onChange={(value) => persist(updateSettingsIn(settingsTarget(), { source_control_writing_style: { mode: wireModes[value] } }))}
        />
      </Row>
      <SwitchRow
        entry={reviewGuides}
        testID="setting-review-guides"
        description={t("settings.commit.reviewGuidesHint")}
        checked={scopedSettings().reviewGuidesEnabled}
        disabled={!settingsWritable()}
        save={(value) => updateSettingsIn(settingsTarget(), { review_guides_enabled: value })}
        reset={{
          visible: scopedSettings().reviewGuidesEnabled,
          disabled: !settingsWritable(),
          save: () => updateSettingsIn(settingsTarget(), { review_guides_enabled: false }),
        }}
      />
      <SettingDisclosure title={t("settings.provider.advanced")} testID="settings-writing-advanced"
        targeted={[templates, writerModel, textModel].some((entry) => entry.id === targetRow())}>
        <SwitchRow
          entry={templates}
          testID="setting-follow-pr-templates"
          description={t("settings.commit.followPrTemplatesHint")}
          checked={scopedSettings().followChangeRequestTemplates}
          disabled={!settingsWritable()}
          save={(value) => updateSettingsIn(settingsTarget(), { source_control_writing_style: { follow_change_request_templates: value } })}
        />
        <TextModelRow
          entry={writerModel}
          description={t("settings.commit.writerModelHint")}
          testID="setting-commit-writer-model"
          field="source_control_writer_model_selection"
          selection={scopedSettings().sourceControlWriterModelSelection}
          fallback={t("settings.commit.useTextModel")}
        />
        <TextModelRow
          entry={textModel}
          description={t("settings.commit.textModelHint")}
          testID="setting-commit-text-model"
          field="text_generation_model_selection"
          selection={scopedSettings().textGenerationModelSelection}
          fallback={t("settings.commit.useAgentModel")}
        />
      </SettingDisclosure>
    </SettingGroup>
  );
}
