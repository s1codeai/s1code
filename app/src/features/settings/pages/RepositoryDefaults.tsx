import { t } from "nsh/i18n";
import { LOCAL, localOnline, settings, workspaces } from "../../../store/session";
import { saveProjectAutoPull, updateSettings } from "../../../store/settings";
import type { DefaultPullRequestMergeMethod } from "../../../store/types";
import { Select } from "../../../ui/Select";
import { SettingGroup } from "../../../ui/Setting";
import { repositorySettingsProject } from "../navigation";
import { Row, SelectRow, settingText, SwitchRow } from "../rows";

const scope = settingText("settings.repository.scope");
const autoPull = settingText("settings.autoPull", { keywords: ["pull", "fast forward"] });
const mergeMethod = settingText("settings.repository.mergeMethod", { keywords: ["Git", "GitHub", "merge", "pull request"] });
const agentCredits = settingText("settings.repository.agentCredits", { keywords: ["Git", "GitHub", "merge", "commit", "squash"] });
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
  const projects = () => workspaces().filter(({ envId }) => envId === LOCAL);
  const project = () => projects().find(({ projectId }) => projectId === repositorySettingsProject())?.projectId;
  const override = () => settings().projectRepositoryDefaults.find(({ projectId }) => projectId === project());
  const autoPullOverride = () => settings().projectAutoPullOverrides.find(({ projectId }) => projectId === project())?.enabled;
  const save = (patch: { default_merge_method?: string | null; remove_agent_credits_on_merge?: boolean | null }) =>
    updateSettings({ repository_defaults: { project_id: project(), ...patch } });
  const mergeOptions = () => methods.map((value) => ({ value, label: methodLabels[value]() }));

  return (
    <SettingGroup label={t("settings.repository.title")}>
      <If when={projects().length}>
        <Row entry={scope}>
          <Select testID="setting-repository-scope" label={scope.label()} value={project() ?? ""}
            options={[
              { value: "", label: t("settings.repository.allProjects") },
              ...projects().map(({ projectId, name }) => ({ value: projectId, label: name })),
            ]}
            onChange={(projectId) => repositorySettingsProject.set(projectId)} />
        </Row>
      </If>
      <If when={project()} else={
        <SwitchRow entry={autoPull} description={t("settings.autoPullHint")} testID="settings-auto-pull"
          checked={settings().defaultAutoPull} disabled={!localOnline()}
          save={(checked) => updateSettings({ default_auto_pull: checked })} />
      }>
        {(id) => <SelectRow entry={autoPull} description={t("settings.repository.projectAutoPullHint")}
          testID="settings-project-auto-pull" value={booleanChoice(autoPullOverride())} disabled={!localOnline()}
          options={repositoryChoices(settings().defaultAutoPull)} save={(value) => saveProjectAutoPull(id(), choiceValue(value), LOCAL)} />}
      </If>
      <SelectRow<DefaultPullRequestMergeMethod | "inherit"> entry={mergeMethod} description={t("settings.repository.mergeMethodHint")}
        testID="setting-default-merge-method" disabled={!localOnline()}
        value={project() ? override()?.defaultMergeMethod ?? "inherit" : settings().defaultMergeMethod}
        options={[
          ...(project() ? [{ value: "inherit" as const, label: t("settings.autoPullDefault", { state: methodLabels[settings().defaultMergeMethod]() }) }] : []),
          ...mergeOptions(),
        ]}
        save={(value) => save({ default_merge_method: wireMethods[value] })} />
      <If when={project()} else={
        <SwitchRow entry={agentCredits} description={t("settings.repository.agentCreditsHint")} testID="setting-remove-agent-credits"
          checked={settings().removeAgentCreditsOnMerge} disabled={!localOnline()}
          save={(checked) => save({ remove_agent_credits_on_merge: checked })} />
      }>
        <SelectRow entry={agentCredits} description={t("settings.repository.agentCreditsHint")}
          testID="setting-project-remove-agent-credits" value={booleanChoice(override()?.removeAgentCreditsOnMerge)}
          disabled={!localOnline()} options={repositoryChoices(settings().removeAgentCreditsOnMerge)}
          save={(value) => save({ remove_agent_credits_on_merge: choiceValue(value) })} />
      </If>
    </SettingGroup>
  );
}
