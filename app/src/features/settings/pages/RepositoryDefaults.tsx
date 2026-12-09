import { t } from "nsh/i18n";
import { scopedSettings, settingsOnline, settingsProjectId, settingsTarget } from "../../environments/target";
import { saveProjectAutoPull, updateSettingsIn } from "../../../store/settings";
import type { DefaultPullRequestMergeMethod } from "../../../store/types";
import { SettingGroup } from "../../../ui/Setting";
import { SelectRow, settingText, SwitchRow } from "../rows";

export const repositoryScope = settingText("settings.repository.scope", { projectScoped: true });
const autoPull = settingText("settings.autoPull", { projectScoped: true, keywords: ["pull", "fast forward"] });
const mergeMethod = settingText("settings.repository.mergeMethod", { projectScoped: true, keywords: ["Git", "GitHub", "merge", "pull request"] });
const agentCredits = settingText("settings.repository.agentCredits", { projectScoped: true, keywords: ["Git", "GitHub", "merge", "commit", "squash"] });
export const repositoryDefaultsRows = [autoPull, mergeMethod, agentCredits];

const methods: DefaultPullRequestMergeMethod[] = ["lastSelected", "merge", "squash", "rebase"];
const methodLabels: Record<DefaultPullRequestMergeMethod, () => string> = {
  lastSelected: () => t("settings.repository.lastSelected"),
  merge: () => t("pr.mergeCommit"),
  squash: () => t("pr.squash"),
  rebase: () => t("pr.rebase"),
};

const wireMethods: Record<DefaultPullRequestMergeMethod | "inherit", string | null> = {
  lastSelected: "last-selected",
  merge: "merge",
  squash: "squash",
  rebase: "rebase",
  inherit: null,
};

function booleanChoice(value: boolean | null | undefined) {
  if (value == null) return "inherit";
  return value ? "on" : "off";
}

function repositoryChoices(global: boolean) {
  return [
    { value: "inherit" as const, label: t("settings.autoPullDefault", { state: global ? t("settings.autoPullOn") : t("settings.autoPullOff") }) },
    { value: "on" as const, label: t("settings.autoPullOn") },
    { value: "off" as const, label: t("settings.autoPullOff") },
  ];
}

function choiceValue(value: ReturnType<typeof booleanChoice>): boolean | null {
  return value === "inherit" ? null : value === "on";
}

export function RepositoryDefaults() {
  const override = () => scopedSettings().projectRepositoryDefaults.find(({ projectId }) => projectId === settingsProjectId());
  const autoPullOverride = () => scopedSettings().projectAutoPullOverrides.find(({ projectId }) => projectId === settingsProjectId())?.enabled;
  const save = (patch: { default_merge_method?: string | null; remove_agent_credits_on_merge?: boolean | null }) =>
    updateSettingsIn(settingsTarget(), { repository_defaults: { project_id: settingsProjectId() ?? undefined, ...patch } });
  const mergeOptions = () => methods.map((value) => ({ value, label: methodLabels[value]() }));

  return (
    <SettingGroup label={t("settings.repository.title")}>
      <If when={settingsProjectId()} else={
        <SwitchRow entry={autoPull} description={t("settings.autoPullHint")} testID="settings-auto-pull"
          checked={scopedSettings().defaultAutoPull} disabled={!settingsOnline()}
          save={(checked) => updateSettingsIn(settingsTarget(), { default_auto_pull: checked })} />
      }>
        {(id) => <SelectRow entry={autoPull} description={t("settings.repository.projectAutoPullHint")}
          testID="settings-project-auto-pull" value={booleanChoice(autoPullOverride())} disabled={!settingsOnline()}
          options={repositoryChoices(scopedSettings().defaultAutoPull)} save={(value) => saveProjectAutoPull(id(), choiceValue(value), settingsTarget())} />}
      </If>
      <SelectRow<DefaultPullRequestMergeMethod | "inherit"> entry={mergeMethod} description={t("settings.repository.mergeMethodHint")}
        testID="setting-default-merge-method" disabled={!settingsOnline()}
        value={settingsProjectId() ? override()?.defaultMergeMethod ?? "inherit" : scopedSettings().defaultMergeMethod}
        options={[
          ...(settingsProjectId() ? [{ value: "inherit" as const, label: t("settings.autoPullDefault", { state: methodLabels[scopedSettings().defaultMergeMethod]() }) }] : []),
          ...mergeOptions(),
        ]}
        save={(value) => save({ default_merge_method: wireMethods[value] })} />
      <If when={settingsProjectId()} else={
        <SwitchRow entry={agentCredits} description={t("settings.repository.agentCreditsHint")} testID="setting-remove-agent-credits"
          checked={scopedSettings().removeAgentCreditsOnMerge} disabled={!settingsOnline()}
          save={(checked) => save({ remove_agent_credits_on_merge: checked })} />
      }>
        <SelectRow entry={agentCredits} description={t("settings.repository.agentCreditsHint")}
          testID="setting-project-remove-agent-credits" value={booleanChoice(override()?.removeAgentCreditsOnMerge)}
          disabled={!settingsOnline()} options={repositoryChoices(scopedSettings().removeAgentCreditsOnMerge)}
          save={(value) => save({ remove_agent_credits_on_merge: choiceValue(value) })} />
      </If>
    </SettingGroup>
  );
}
