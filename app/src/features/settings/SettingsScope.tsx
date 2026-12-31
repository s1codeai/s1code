import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { groupBy } from "../../lib/collections";
import { connectionDetail } from "../../shared/connection";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { environmentName } from "../../shared/names";
import { environmentOf, environments, isInterrupted, LOCAL } from "../../store/session";
import type { EnvironmentView } from "../../store/types";
import { Icon } from "../../ui/Icon";
import { Menu, MenuItem, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { setEveryMachineTarget, setSettingsTarget, settingsTarget, targetsEveryMachine } from "../environments/target";

const machinesByName = computed(() => groupBy(environments(), env => environmentName(env)));

function machineLabel(machine: EnvironmentView): string {
  const name = environmentName(machine);
  const duplicate = machinesByName().get(name)?.some(other => other.envId !== machine.envId);
  return duplicate ? `${name} · ${machine.routes.find((route) => route.inUse)?.origin ?? machine.envId}` : name;
}

export const settingsMachineChoice = () =>
  environments().length > 1 || (!environmentOf(settingsTarget()) && environments().length > 0);

function EveryMachineIcon() {
  return <Icon name="web" size={16} tone={environments().some((machine) => isInterrupted(machine.envId)) ? "warning" : "3"} />;
}

export function SettingsScope(props: {
  machineTestID?: string;
  everyMachine?: { note?: string };
  machineNote?: (envId: string) => string | undefined;
  onMachineChange?: () => void;
}) {
  const every = () => props.everyMachine !== undefined && targetsEveryMachine();
  const machineID = () => props.machineTestID ?? "settings-scope-machine";
  const machineName = () => {
    const machine = environmentOf(settingsTarget());
    if (machine) return machineLabel(machine);
    return settingsTarget() === LOCAL ? environmentName(undefined) : t("settings.scope.unavailable");
  };
  const chooseMachine = (envId: string) => {
    const changed = envId !== settingsTarget();
    setSettingsTarget(envId);
    if (changed) props.onMachineChange?.();
  };
  return (
    <If when={settingsMachineChoice()}>
      <View class="min-w-0 shrink flex-row items-center" testID="settings-scope">
        <Menu
          label={t("settings.target")}
          align="end"
          trigger={<MenuTrigger variant="picker" testID={machineID()} label={every() ? t("usage.machine.all") : machineName()}
            leading={<If when={every()} else={<EnvIndicator size={16} envId={settingsTarget()} />}><EveryMachineIcon /></If>} />}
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
                leading={<EnvIndicator size={16} envId={machine().envId} />}
                label={machineLabel(machine())}
                hint={isInterrupted(machine().envId) ? connectionDetail(machine()) : undefined}
                description={props.machineNote?.(machine().envId)}
                onSelect={() => chooseMachine(machine().envId)}
              />
            )}
          </Each>
        </Menu>
      </View>
    </If>
  );
}
