import { View } from "nsh";
import { t } from "nsh/i18n";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { environmentName } from "../../shared/names";
import { environmentOf, environments, LOCAL } from "../../store/session";
import type { EnvironmentView } from "../../store/types";
import { Select } from "../../ui/Select";
import { Txt } from "../../ui/Txt";
import {
  setProjectSettingsTarget,
  setSettingsTarget,
  settingsProjectId,
  settingsProjects,
  settingsTarget,
} from "../environments/target";

export function SettingsScopeSentence(props: { projectTestID?: string; machineTestID?: string; onMachineChange?: () => void }) {
  const env = () => environmentOf(settingsTarget());
  const project = () => props.projectTestID ? settingsProjectId() : null;
  const projectOptions = () => {
    const choices = [
      { value: "", label: t("settings.repository.allProjects") },
      ...settingsProjects().map(({ projectId, name, workspaceRoot }) => ({ value: projectId, label: name, description: workspaceRoot })),
    ];
    const id = project();
    return id && !choices.some(({ value }) => value === id)
      ? [...choices, { value: id, label: t("settings.scope.unavailable") }]
      : choices;
  };
  const machineLabel = (machine: EnvironmentView) => {
    const name = environmentName(machine);
    const duplicate = environments().some((other) => other.envId !== machine.envId && environmentName(other) === name);
    return duplicate ? `${name} · ${machine.routes.find((route) => route.inUse)?.origin ?? machine.envId}` : name;
  };
  const fixedMachine = () => {
    const machine = env();
    if (machine) return machineLabel(machine);
    return settingsTarget() === LOCAL ? environmentName(undefined) : t("settings.scope.unavailable");
  };
  const machineOptions = () => {
    const choices = environments().map((machine) => ({
      value: machine.envId,
      label: machineLabel(machine),
      description: machine.connection !== "online" ? t("settings.targetOffline") : undefined,
      leading: () => <EnvIndicator envId={machine.envId} />,
    }));
    return env() ? choices : [...choices, { value: settingsTarget(), label: fixedMachine() }];
  };
  return (
    <View class="mb-3 flex-row flex-wrap items-center gap-x-2 gap-y-1 px-3" testID="settings-scope">
      <Txt size="small" tone="3">{props.projectTestID ? t("settings.scope.for") : t("settings.scope.onMachine")}</Txt>
      <If when={props.projectTestID}>
        {(testID) => <>
          <Select testID={testID()} value={project() ?? ""} label={t("settings.scope.project")}
            options={projectOptions()}
            onChange={(id) => setProjectSettingsTarget(settingsTarget(), id || null)} />
          <Txt size="small" tone="3">{t("settings.scope.on")}</Txt>
        </>}
      </If>
      <If when={!project() && (environments().length > 1 || (!env() && environments().length > 0))} else={
        <View class="max-w-[240px] flex-row items-center gap-1.5" testID="settings-scope-machine-fixed">
          <EnvIndicator envId={settingsTarget()} />
          <Txt size="small" lines={1} shrink>{fixedMachine()}</Txt>
        </View>
      }>
        <Select testID={props.machineTestID ?? "settings-scope-machine"} value={settingsTarget()} label={t("settings.target")}
          options={machineOptions()}
          onChange={(envId) => {
            setSettingsTarget(envId);
            props.onMachineChange?.();
          }} />
      </If>
    </View>
  );
}
