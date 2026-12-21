import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { groupBy } from "../../lib/collections";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { environmentName, shortPath } from "../../shared/names";
import { environmentOf, environments, isInterrupted, LOCAL } from "../../store/session";
import type { EnvironmentView } from "../../store/types";
import { Icon } from "../../ui/Icon";
import { Menu, MenuItem, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { TitleSeparator } from "../../ui/Setting";
import {
  setEveryMachineTarget,
  setProjectSettingsTarget,
  setSettingsTarget,
  settingsProject,
  settingsProjectId,
  settingsProjects,
  settingsTarget,
  targetsEveryMachine,
} from "../environments/target";

const machinesByName = computed(() => groupBy(environments(), env => environmentName(env)));

function machineLabel(machine: EnvironmentView): string {
  const name = environmentName(machine);
  const duplicate = machinesByName().get(name)?.some(other => other.envId !== machine.envId);
  return duplicate ? `${name} · ${machine.routes.find((route) => route.inUse)?.origin ?? machine.envId}` : name;
}

export const settingsMachineChoice = () =>
  environments().length > 1 || (!environmentOf(settingsTarget()) && environments().length > 0);

function EveryMachineIcon() {
  return <Icon name="web" size={14} tone={environments().some((machine) => isInterrupted(machine.envId)) ? "warning" : "3"} />;
}

export function SettingsScope(props: {
  projectTestID?: string;
  machineTestID?: string;
  everyMachine?: { note?: string };
  machineNote?: (envId: string) => string | undefined;
  onMachineChange?: () => void;
  bare?: boolean;
}) {
  const env = () => environmentOf(settingsTarget());
  const every = () => props.everyMachine !== undefined && targetsEveryMachine();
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
    return settingsProject()?.name ?? t("settings.scope.unavailable");
  };
  const projectChoice = () => props.projectTestID !== undefined && (settingsProjects().length > 0 || project() !== null);
  const chooseMachine = (envId: string) => {
    setEveryMachineTarget(false);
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
            trigger={<MenuTrigger variant="picker" testID={machineID()} label={every() ? t("usage.machine.all") : machineName()}
              leading={<If when={every()} else={<EnvIndicator envId={settingsTarget()} />}><EveryMachineIcon /></If>} />}
          >
            <If when={environments().length > 1 ? props.everyMachine : undefined}>
              {(option) => (
                <>
                  <MenuItem
                    testID={`${machineID()}-all`}
                    checkable
                    checked={every()}
                    leading={<EveryMachineIcon />}
                    label={t("usage.machine.all")}
                    description={option().note}
                    onSelect={() => setEveryMachineTarget(true)}
                  />
                  <MenuSeparator />
                </>
              )}
            </If>
            <Each of={environments()} key={(machine) => machine.envId}>
              {(machine) => (
                <MenuItem
                  testID={`${machineID()}-${machine().envId}`}
                  checkable
                  checked={!every() && machine().envId === settingsTarget()}
                  leading={<EnvIndicator envId={machine().envId} />}
                  label={machineLabel(machine())}
                  description={machine().connection !== "online" ? t("settings.targetOffline") : props.machineNote?.(machine().envId)}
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
              <Menu label={t("settings.scope.project")} trigger={<MenuTrigger variant="picker" testID={testID()} label={projectName()} />}>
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
                      path={shortPath(entry().workspaceRoot)}
                      hint={entry().workspaceRoot}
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
