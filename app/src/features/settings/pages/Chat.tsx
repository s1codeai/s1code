import { platform, View } from "nsh";
import { t } from "nsh/i18n";
import { persist } from "../../../shared/feedback";
import { sendShortcuts } from "../../../shared/shortcuts";
import { pickerSelection } from "../../../store/models";
import { agentsIn } from "../../../store/session";
import { saveChatDefaults, updateSettingsIn, type ChatDefaultsPatch } from "../../../store/settings";
import { supportsWorkModels } from "../../../store/workstreams";
import type { FollowUp, ModelSelectionView, WorkRow } from "../../../store/types";
import { keyParts } from "../../../ui/keys";
import { SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { Txt } from "../../../ui/Txt";
import { ModelPicker } from "../../composer/ModelPicker";
import { scopedSettings, settingsTarget, settingsWritable } from "../../environments/target";
import { prefs, setPref } from "../prefs";
import { pinnedStart } from "../projects/overrides";
import { Row, SegmentedRow, settingText, SwitchRow, type SettingEntry } from "../rows";
import { SettingsScope } from "../SettingsScope";
import { TextModelRow } from "../TextModelRow";
import { workRows } from "../../workstream/work";
import { WorkModelRow } from "../WorkModelRow";

const rows = {
  start: settingText("settings.start", { aliases: ["settings.start.lastUsed", "settings.model.default", "settings.model.effort"] }),
  runIn: settingText("settings.runIn", { aliases: ["new.worktree.current"], keywords: ["worktree"] }),
  followUp: settingText("settings.followUp", { aliases: ["settings.followQueue", "settings.followSteer"] }),
  continueAfterRestart: settingText("settings.continueAfterRestart"),
  titles: settingText("settings.titlesBy"),
  sendKey: settingText("settings.sendKey"),
};

const work: Record<WorkRow, SettingEntry> = {
  light: settingText("work.light"),
  standard: settingText("work.standard"),
  heavy: settingText("work.heavy"),
  review: settingText("work.review"),
  stronger: settingText("work.stronger"),
};

const weighs = () => supportsWorkModels(settingsTarget());

export const chatRows = () => [...Object.values(rows), ...(weighs() ? Object.values(work) : [])];

const save = (patch: ChatDefaultsPatch) => saveChatDefaults(settingsTarget(), patch);

function StartWith() {
  const catalog = () => agentsIn(settingsTarget()).filter((agent) => agent.enabled);
  const pinned = () => pinnedStart(settingsTarget());
  const seed = () => {
    const first = catalog().find((agent) => agent.available);
    return pinned()?.selection ?? (first && pickerSelection(settingsTarget(), first.agentId));
  };
  const choose = (selection: ModelSelectionView) => updateSettingsIn(settingsTarget(), {
    chat_defaults: { agent_id: selection.agentId },
    agent_model_patch: { agent_id: selection.agentId, default_model: selection.modelId, default_effort: selection.effort },
  });
  return (
    <Row
      reserve
      entry={rows.start}
      description={t("settings.startHint")}
      reset={{ visible: pinned() !== undefined, disabled: !settingsWritable(), save: () => save({ agent_id: null }) }}
    >
      <If when={settingsWritable() && seed()} else={<Txt size="small" tone="3">{t("settings.start.lastUsed")}</Txt>}>
        <ModelPicker
          envId={settingsTarget()}
          catalog={catalog()}
          testID="setting-start-with"
          agentTestID="setting-start-with-agent"
          selection={seed()}
          triggerLabel={pinned() ? undefined : t("settings.start.lastUsed")}
          onChoose={(selection) => {
            if (!selection.modelId) return;
            return persist(choose(selection));
          }}
        />
      </If>
    </Row>
  );
}

export function ChatPage() {
  return (
    <View testID="settings-page-chat">
      <SettingsHeader title={t("settings.page.chat")} />
      <SettingGroup label={t("settings.group.chats")} trailing={<SettingsScope />}>
        <StartWith />
        <SegmentedRow
          entry={rows.runIn}
          testID="setting-default-workspace"
          disabled={!settingsWritable()}
          value={scopedSettings().defaultToWorktree ? "worktree" : "local"}
          options={[
            { value: "local", label: t("settings.runIn.folder") },
            { value: "worktree", label: t("settings.runIn.worktree") },
          ]}
          save={(mode) => save({ mode })}
        />
        <SegmentedRow<FollowUp>
          entry={rows.followUp}
          description={scopedSettings().followUp === "queue" ? t("settings.followQueueHint") : t("settings.followSteerHint")}
          testID="setting-follow-up"
          disabled={!settingsWritable()}
          value={scopedSettings().followUp}
          options={[
            { value: "queue", label: t("settings.followQueue") },
            { value: "steer", label: t("settings.followSteer") },
          ]}
          save={(value) => save({ follow_up: value })}
        />
        <SwitchRow
          entry={rows.continueAfterRestart}
          description={t("settings.continueAfterRestartHint")}
          testID="setting-continue-after-restart"
          disabled={!settingsWritable()}
          checked={scopedSettings().continueAfterRestart}
          save={(enabled) => save({ continue_after_restart: enabled })}
        />
        <TextModelRow
          entry={rows.titles}
          testID="setting-text-model"
          field="text_generation_model_selection"
          selection={scopedSettings().textGenerationModelSelection}
          fallback={t("settings.textModel.chatAgent")}
        />
      </SettingGroup>
      <If when={weighs()}>
        <SettingGroup label={t("settings.group.work")}>
          <Each of={workRows} key={(row) => row}>{(row) => <WorkModelRow row={row()} entry={work[row()]} />}</Each>
        </SettingGroup>
      </If>
      <SettingGroup label={t("settings.group.composer")}>
        <SegmentedRow
          entry={rows.sendKey}
          description={t("settings.sendKeyHint")}
          testID="setting-send-key"
          value={prefs().sendKey}
          options={[
            { value: "enter", label: t("settings.sendEnter"), testID: "send-enter" },
            { value: "mod-enter", label: platform.os === "windows" ? keyParts(sendShortcuts["mod-enter"]).join("+") : t("settings.sendModEnter"), testID: "send-mod-enter" },
          ]}
          save={(value) => setPref("sendKey", value)}
        />
      </SettingGroup>
    </View>
  );
}
