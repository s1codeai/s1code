import { signal } from "nsh";
import { t } from "nsh/i18n";
import { persist } from "../../../shared/feedback";
import { isLive, settings, workspaces } from "../../../store/session";
import { updateSettings } from "../../../store/settings";
import type { BranchNamingMode } from "../../../store/types";
import { Select } from "../../../ui/Select";
import { SettingGroup } from "../../../ui/Setting";
import { TextField } from "../../../ui/TextField";
import { Row, settingText } from "../rows";

export const branchNamingEntry = settingText("settings.branchNaming", {
  aliases: ["settings.branchNamingPrefix", "settings.branchNamingInstructions"],
  keywords: ["Git"],
});
const scopeEntry = settingText("settings.branchNamingScope");
const prefixEntry = settingText("settings.branchNamingPrefix");
const instructionsEntry = settingText("settings.branchNamingInstructions");

const labels: Record<BranchNamingMode, () => string> = {
  static: () => t("settings.branchNamingStatic"),
  semantic: () => t("settings.branchNamingSemantic"),
  custom: () => t("settings.branchNamingCustom"),
};

type Patch = { mode?: BranchNamingMode | null; prefix?: string | null; instructions?: string | null };

export function BranchNaming() {
  const selected = signal("");
  const project = () => workspaces().find(({ projectId }) => projectId === selected());
  const override = () => settings().projectBranchNamingOverrides.find(({ projectId }) => projectId === project()?.projectId);
  const mode = () => override()?.mode ?? settings().branchNamingMode;
  const prefix = () => override()?.prefix ?? settings().branchNamePrefix;
  const instructions = () => override()?.instructions ?? settings().branchNameInstructions;
  const save = (change: Patch) => updateSettings({ branch_naming: { project_id: project()?.projectId, ...change } });

  return (
    <SettingGroup label={t("settings.worktree.branches")}>
      <If when={workspaces().length > 0}>
        <Row entry={scopeEntry}>
          <Select testID="setting-branch-naming-scope" label={scopeEntry.label()} value={project()?.projectId ?? ""}
            options={[
              { value: "", label: t("settings.branchNamingDefaults") },
              ...workspaces().map(({ projectId, name }) => ({ value: projectId, label: name })),
            ]} onChange={(value) => selected.set(value)} />
        </Row>
      </If>
      <Row entry={branchNamingEntry} description={t("settings.branchNamingHint")}
        effect={mode() === "semantic" ? t("settings.branchNamingSemanticHint") : undefined}
        reset={{ visible: project() ? override()?.mode != null : mode() !== "static", disabled: !isLive(), save: () => save({ mode: null }) }}>
        <Select<BranchNamingMode | ""> testID="setting-branch-naming-mode" label={branchNamingEntry.label()}
          value={project() ? override()?.mode ?? "" : mode()} disabled={!isLive()}
          options={[
            ...(project() ? [{ value: "" as const, label: t("settings.branchNamingInherited", { mode: labels[settings().branchNamingMode]() }) }] : []),
            ...Object.entries(labels).map(([value, label]) => ({ value: value as BranchNamingMode, label: label() })),
          ]}
          onChange={(value) => persist(save({ mode: value || null }))}
        />
      </Row>
      <If when={mode() === "static"}>
        <Row entry={prefixEntry} description={t("settings.branchNamingPrefixHint")}
          effect={project() && override()?.prefix == null ? t("settings.repository.inherited") : undefined}
          reset={{ visible: project() ? override()?.prefix != null : prefix() !== settings().defaultBranchNamePrefix,
            disabled: !isLive(), save: () => save({ prefix: null }) }}>
          <TextField testID="setting-branch-name-prefix" width="small" label={prefixEntry.label()}
            placeholder={t("settings.branchNamingNoPrefix")} value={prefix()} disabled={!isLive()}
            onCommit={(value) => persist(save({ prefix: value }))} />
        </Row>
      </If>
      <If when={mode() === "custom"}>
        <Row entry={instructionsEntry} description={t("settings.branchNamingCustomHint")}
          effect={project() && override()?.instructions == null ? t("settings.repository.inherited") : undefined}
          reset={{ visible: project() ? override()?.instructions != null : instructions() !== "", disabled: !isLive(), save: () => save({ instructions: null }) }}
          body={<TextField testID="setting-branch-name-instructions" multiline width="full" label={instructionsEntry.label()}
            placeholder={t("settings.branchNamingInstructionsPlaceholder")} value={instructions()} disabled={!isLive()}
            onCommit={(value) => persist(save({ instructions: value }))} />}
        />
      </If>
    </SettingGroup>
  );
}
