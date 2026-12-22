import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { projectKey, workspacesIn } from "../../../store/session";
import { RadioRows } from "../../../ui/Radio";
import { SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { Icon } from "../../../ui/Icon";
import { Txt } from "../../../ui/Txt";
import { persist } from "../../../shared/feedback";
import { permissionHint, permissionLabel, permissionModes } from "../../composer/permission";
import { scopedSettings, settingsTarget, settingsWritable } from "../../environments/target";
import { projectOverrides, savePermission } from "../projects/overrides";
import { openProjectSettings } from "../navigation";
import { settingText, Target } from "../rows";
import { SettingsScope } from "../SettingsScope";

const defaultPermission = settingText("settings.defaultPermission", {
  aliases: ["permission.askEveryTime", "permission.autoEdit", "permission.auto", "permission.fullAccess"],
  keywords: ["approval", "sandbox"],
});

export const permissionRows = () => [defaultPermission];

export function PermissionsPage() {
  const own = computed(() => workspacesIn(settingsTarget()).flatMap((project) => {
    const mode = projectOverrides.permission.value(project);
    const chosen = permissionModes.find((candidate) => candidate === mode);
    return chosen ? [{ project, label: permissionLabel(chosen) }] : [];
  }));
  return (
    <View testID="settings-page-permissions">
      <SettingsHeader title={t("settings.page.permissions")} trailing={<SettingsScope />} />
      <Target entry={defaultPermission}>
        <SettingGroup label={t("settings.group.newChats")}>
          <RadioRows
            testID="setting-default-permission"
            label={defaultPermission.label()}
            value={scopedSettings().defaultPermission}
            disabled={!settingsWritable()}
            options={permissionModes.map((mode) => ({ value: mode, label: permissionLabel(mode), description: permissionHint(mode) }))}
            onChange={(mode) => persist(savePermission(settingsTarget(), mode))}
          />
        </SettingGroup>
      </Target>
      <If when={own().length > 0}>
        <SettingGroup label={t("settings.permission.ownProjects")}>
          <Each of={own()} key={(row) => projectKey(row.project)}>
            {(row) => (
              <SettingRow title={row().project.name} testID={`permission-project-${row().project.projectId}`} leading={<Icon name="folder" size={16} tone="3" />}
                onPress={() => openProjectSettings(row().project.envId, row().project.projectId)}>
                <Txt size="small" tone="3" lines={1}>{row().label}</Txt>
                <Icon name="chevron-right" size={14} tone="4" />
              </SettingRow>
            )}
          </Each>
        </SettingGroup>
      </If>
    </View>
  );
}
