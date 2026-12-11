import { View } from "nsh";
import { t } from "nsh/i18n";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { environmentName } from "../../shared/names";
import { environmentOf, environments, LOCAL } from "../../store/session";
import type { EnvironmentView } from "../../store/types";
import { Menu, MenuItem, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { TitleSeparator } from "../../ui/Setting";
import {
  setProjectSettingsTarget,
  setSettingsTarget,
  settingsProjectId,
  settingsProjects,
  settingsTarget,
} from "../environments/target";

function machineLabel(machine: EnvironmentView): string {
  const name = environmentName(machine);
  const duplicate = environments().some((other) => other.envId !== machine.envId && environmentName(other) === name);
  return duplicate ? `${name} · ${machine.routes.find((route) => route.inUse)?.origin ?? machine.envId}` : name;
}

export const settingsMachineChoice = () =>
  environments().length > 1 || (!environmentOf(settingsTarget()) && environments().length > 0);

export function SettingsScope(props: { projectTestID?: string; machineTestID?: string; onMachineChange?: () => void; bare?: boolean }) {
  const env = () => environmentOf(settingsTarget());
  const machineID = () => props.machineTestID ?? "settings-scope-machine";
  const machineName = () => {
    const machine = env();
    if (machine) return machineLabel(machine);
    return settingsTarget() === LOCAL ? environmentName(undefined) : t("settings.scope.unavailable");
  };
  const machineChoice = settingsMachineChoice;
  const project = () => (props.projectTestID ? settingsProjectId() : null);
  const projectName = () => {
    const id = project();
    if (!id) return t("settings.repository.allProjects");
    return settingsProjects().find((entry) => entry.projectId === id)?.name ?? t("settings.scope.unavailable");
  };
  const projectChoice = () => props.projectTestID !== undefined && (settingsProjects().length > 0 || project() !== null);
  const chooseMachine = (envId: string) => {
    if (envId === settingsTarget() && project() === null) return;
    setSettingsTarget(envId);
    props.onMachineChange?.();
  };
  return (
    <If when={machineChoice() || projectChoice()}>
      <View class="min-w-0 shrink flex-row items-center gap-1" testID="settings-scope">
        <If when={machineChoice()}>
          <If when={!props.bare}><TitleSeparator /></If>
          <Menu
            label={t("settings.target")}
            testID={machineID()}
            trigger={<MenuTrigger variant="picker" testID={machineID()} leading={<EnvIndicator envId={settingsTarget()} />} label={machineName()} />}
          >
            <Each of={environments()} key={(machine) => machine.envId}>
              {(machine) => (
                <MenuItem
                  testID={`${machineID()}-${machine().envId}`}
                  checkable
                  checked={machine().envId === settingsTarget()}
                  leading={<EnvIndicator envId={machine().envId} />}
                  label={machineLabel(machine())}
                  description={machine().connection !== "online" ? t("settings.targetOffline") : undefined}
                  onSelect={() => chooseMachine(machine().envId)}
                />
              )}
            </Each>
          </Menu>
        </If>
        <If when={projectChoice() ? props.projectTestID : undefined}>
          {(testID) => (
            <>
              <If when={!props.bare || machineChoice()}><TitleSeparator /></If>
              <Menu label={t("settings.scope.project")} testID={testID()} trigger={<MenuTrigger variant="picker" testID={testID()} label={projectName()} />}>
                <MenuItem
                  testID={`${testID()}-default`}
                  checkable
                  checked={project() === null}
                  label={t("settings.repository.allProjects")}
                  onSelect={() => setProjectSettingsTarget(settingsTarget(), null)}
                />
                <If when={settingsProjects().length > 0}><MenuSeparator /></If>
                <Each of={settingsProjects()} key={(entry) => entry.projectId}>
                  {(entry) => (
                    <MenuItem
                      testID={`${testID()}-${entry().projectId}`}
                      checkable
                      checked={entry().projectId === project()}
                      label={entry().name}
                      description={entry().workspaceRoot}
                      onSelect={() => setProjectSettingsTarget(settingsTarget(), entry().projectId)}
                    />
                  )}
                </Each>
              </Menu>
            </>
          )}
        </If>
      </View>
    </If>
  );
}
