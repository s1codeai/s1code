import { t } from "nsh/i18n";
import { persist } from "../../../shared/feedback";
import { scopedSettings, settingsOnline, settingsProjectId, settingsTarget } from "../../environments/target";
import { updateSettingsIn } from "../../../store/settings";
import type { BranchNamingMode } from "../../../store/types";
import { Select } from "../../../ui/Select";
import { SettingGroup } from "../../../ui/Setting";
import { TextField } from "../../../ui/TextField";
import { Row, settingText } from "../rows";

export const branchNamingEntry = settingText("settings.branchNaming", {
  aliases: ["settings.branchNamingPrefix", "settings.branchNamingInstructions"],
  projectScoped: true,
});
const prefixEntry = settingText("settings.branchNamingPrefix");
const instructionsEntry = settingText("settings.branchNamingInstructions");

const labels: Record<BranchNamingMode, () => string> = {
  static: () => t("settings.branchNamingStatic"),
  semantic: () => t("settings.branchNamingSemantic"),
  custom: () => t("settings.branchNamingCustom"),
};

type Patch = { mode?: BranchNamingMode | null; prefix?: string | null; instructions?: string | null };

export function BranchNaming() {
  const override = () => scopedSettings().projectBranchNamingOverrides.find(({ projectId }) => projectId === settingsProjectId());
  const mode = () => override()?.mode ?? scopedSettings().branchNamingMode;
  const prefix = () => override()?.prefix ?? scopedSettings().branchNamePrefix;
  const instructions = () => override()?.instructions ?? scopedSettings().branchNameInstructions;
  const save = (change: Patch) => updateSettingsIn(settingsTarget(), { branch_naming: { project_id: settingsProjectId() ?? undefined, ...change } });

  return (
    <SettingGroup label={t("settings.worktree.branches")}>
      <Row entry={branchNamingEntry} description={t("settings.branchNamingHint")}
        effect={mode() === "semantic" ? t("settings.branchNamingSemanticHint") : undefined}
        reset={{ visible: settingsProjectId() ? override()?.mode != null : mode() !== "static", disabled: !settingsOnline(), save: () => save({ mode: null }) }}>
        <Select<BranchNamingMode | ""> testID="setting-branch-naming-mode" label={branchNamingEntry.label()}
          value={settingsProjectId() ? override()?.mode ?? "" : mode()} disabled={!settingsOnline()}
          options={[
            ...(settingsProjectId() ? [{ value: "" as const, label: t("settings.branchNamingInherited", { mode: labels[scopedSettings().branchNamingMode]() }) }] : []),
            ...Object.entries(labels).map(([value, label]) => ({ value: value as BranchNamingMode, label: label() })),
          ]}
          onChange={(value) => persist(save({ mode: value || null }))}
        />
      </Row>
      <If when={mode() === "static"}>
        <Row entry={prefixEntry} description={t("settings.branchNamingPrefixHint")}
          effect={settingsProjectId() && override()?.prefix == null ? t("settings.repository.inherited") : undefined}
          reset={{ visible: settingsProjectId() ? override()?.prefix != null : prefix() !== scopedSettings().defaultBranchNamePrefix,
            disabled: !settingsOnline(), save: () => save({ prefix: null }) }}>
          <TextField testID="setting-branch-name-prefix" width="small" label={prefixEntry.label()}
            placeholder={t("settings.branchNamingNoPrefix")} value={prefix()} disabled={!settingsOnline()}
            onCommit={(value) => persist(save({ prefix: value }))} />
        </Row>
      </If>
      <If when={mode() === "custom"}>
        <Row entry={instructionsEntry} description={t("settings.branchNamingCustomHint")}
          effect={settingsProjectId() && override()?.instructions == null ? t("settings.repository.inherited") : undefined}
          reset={{ visible: settingsProjectId() ? override()?.instructions != null : instructions() !== "", disabled: !settingsOnline(), save: () => save({ instructions: null }) }}
          body={<TextField testID="setting-branch-name-instructions" multiline width="full" label={instructionsEntry.label()}
            placeholder={t("settings.branchNamingInstructionsPlaceholder")} value={instructions()} disabled={!settingsOnline()}
            onCommit={(value) => persist(save({ instructions: value }))} />}
        />
      </If>
    </SettingGroup>
  );
}
