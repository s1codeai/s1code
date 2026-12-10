import { View } from "nsh";
import { t } from "nsh/i18n";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { environmentName } from "../../shared/names";
import type { EnvironmentView, UsageStatus, UsageView } from "../../store/types";
import { isNarrow } from "../../ui/layout";
import { Menu, MenuItem, MenuNote, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { Txt } from "../../ui/Txt";
import { toggleUsageMachine, type UsageSelection } from "./machines";

export const usageStatusLabel: Record<UsageStatus, () => string> = {
  loading: () => t("usage.machine.scanning"),
  offline: () => t("usage.machine.offline"),
  error: () => t("usage.unavailable"),
  ready: () => t("usage.machine.ready"),
  partial: () => t("usage.machine.partial"),
  updateRequired: () => t("usage.machine.updateRequired"),
};

export function UsageMachineFilter(props: {
  machines: EnvironmentView[];
  selected: EnvironmentView[];
  allSelected: boolean;
  view: UsageView | null;
  onChange: (selection: UsageSelection) => void;
}) {
  const selectedIds = () => props.selected.map((env) => env.envId);
  const label = () => {
    if (props.allSelected) return t("usage.machine.all");
    const only = props.selected.length === 1 ? props.selected[0] : undefined;
    if (only) return environmentName(only);
    return props.selected.length === 0
      ? t("usage.machine.none")
      : t("usage.machine.count", { count: props.selected.length });
  };
  function detail(env: EnvironmentView) {
    const status = props.view?.machines.find((machine) => machine.envId === env.envId)?.status;
    if (status) return usageStatusLabel[status]();
    if (env.connection !== "online") return usageStatusLabel.offline();
    if (!props.view && selectedIds().includes(env.envId)) return usageStatusLabel.loading();
    return undefined;
  }
  return (
    <View class="min-w-0 shrink flex-row items-center gap-2">
      <If when={!isNarrow()}><Txt tone="3">{t("usage.machine.separator")}</Txt></If>
      <Menu
        label={t("usage.machine.filter")}
        testID="usage-machine-filter"
        trigger={<MenuTrigger variant="picker" testID="usage-machine-filter" label={label()} />}
      >
        <MenuItem
          testID="usage-machine-all"
          checkable="multiple"
          checked={props.allSelected}
          closeOnSelect={false}
          label={t("usage.machine.all")}
          onSelect={() => props.onChange(props.allSelected ? new Set() : null)}
        />
        <MenuSeparator />
        <Each of={props.machines} key={(env) => env.envId}>
          {(env) => (
            <MenuItem
              testID={`usage-machine-${env().envId}`}
              checkable="multiple"
              checked={selectedIds().includes(env().envId)}
              closeOnSelect={false}
              leading={<EnvIndicator envId={env().envId} />}
              label={environmentName(env())}
              description={detail(env())}
              onSelect={() => props.onChange(toggleUsageMachine(props.machines.length, selectedIds(), env().envId))}
            />
          )}
        </Each>
        <If when={(props.view?.duplicateSources.length ?? 0) > 0}>
          <MenuSeparator />
          <MenuNote text={t("usage.machine.duplicates")} />
          <Each of={props.view?.duplicateSources ?? []} key={(source) => JSON.stringify([source.envId, source.path])}>
            {(source) => <MenuNote text={`${environmentName(props.machines.find((env) => env.envId === source().envId))} · ${source().path}`} />}
          </Each>
        </If>
      </Menu>
    </View>
  );
}
