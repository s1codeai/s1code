import { computed, keymap, signal, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import type { ConnectEnvironmentView, EnvironmentView } from "../../store/types";
import { dialogShown } from "../../ui/Dialog";
import { Button } from "../../ui/Button";
import { Segmented } from "../../ui/Segmented";
import { SettingGroup, SettingsHeader } from "../../ui/Setting";
import { leaveRow, lightRow, targetRow } from "../settings/navigation";
import { Target } from "../settings/rows";
import { AddMachine, addMachineEntry } from "./AddMachine";
import { CloudRow } from "./CloudRow";
import { MachineDetail } from "./MachineDetail";
import { accessRevision, refreshAccess } from "./Access";
import { usePeerLists } from "./map/peerLines";
import { MachineMap } from "./map/MachineMap";
import type { RelayAvailability } from "./map/relayAvailability";

export function MachinesSection(props: {
  machines: EnvironmentView[];
  cloud: ConnectEnvironmentView[];
  relayAvailability: ReadonlyMap<string, RelayAvailability>;
  selected: string;
  onSelect: (envId: string) => void;
  actions?: JSX.Element;
  children?: JSX.Element;
}) {
  const width = signal(0);
  const map = signal(true);
  const picked = signal<string | null>(null);
  const wide = () => width() >= 560;
  const adding = () => targetRow() === addMachineEntry.id;
  let heading: ViewRef | undefined;
  const frame = pending();
  const show = () => frame.frame(() => heading?.reveal({ vertical: "nearest", animated: false }));
  const ordered = computed(() => {
    const rank = (env: EnvironmentView) => env.kind === "local" ? 0 : Number(!env.pinned) + 1;
    return [...props.machines].sort((a, b) => rank(a) - rank(b));
  });
  const directory = usePeerLists(ordered, accessRevision);
  const current = computed(() => {
    const env = ordered().find((entry) => entry.envId === props.selected) ?? ordered()[0];
    return env ? [env] : [];
  });
  let known = new Set(props.machines.map((env) => env.envId));
  watch(() => props.machines.map((env) => env.envId), (ids) => {
    const arrived = ids.find((id) => !known.has(id));
    known = new Set(ids);
    if (!adding() || !arrived) return;
    targetRow.set(null);
    props.onSelect(arrived);
  });
  watch(targetRow, (target) => {
    if (target) picked.set(null);
    if (target === addMachineEntry.id) show();
  });
  watch(computed(() => adding() && !!ordered().length && !dialogShown()), (active) => active
    ? keymap.bind("escape", () => targetRow.set(null), { when: "notEditing", forFocus: true }) : undefined);
  const add = () => {
    if (adding()) return targetRow.set(null);
    lightRow(addMachineEntry.id);
    leaveRow(addMachineEntry.id);
  };
  return (
    <View onLayout={({ bounds }) => width.set(bounds.size.width)}>
      <SettingsHeader title={t("settings.page.machines")} titleTrailing={
        <If when={wide() && ordered().length > 0}>
          <Segmented<"map" | "list"> label={t("map.view")} value={map() ? "map" : "list"}
            options={[
              { value: "map", label: t("map.graph"), testID: "env-map-graph" },
              { value: "list", label: t("map.list"), testID: "env-map-list" },
            ]} onChange={(value) => map.set(value === "map")} />
        </If>
      } trailing={<>
        {props.actions}
        <If when={ordered().length > 0}>
          <Button label={adding() ? t("common.close") : t("machines.add")} variant="outline" icon={adding() ? "close" : "plus"}
            labels={[t("common.close"), t("machines.add")]}
            selected={adding()} testID="machines-add" onPress={add} />
        </If>
      </>} />
      {props.children}
      <If when={adding() || !ordered().length}>
        <View class="relative">
          <View ref={(view) => { heading = view; }} class="pointer-events-none absolute inset-x-0 top-0 h-36" />
          <Target entry={addMachineEntry}><AddMachine /></Target>
        </View>
      </If>
      <If when={ordered().length > 0}>
        <MachineMap
          machines={ordered()}
          directory={directory}
          refresh={refreshAccess}
          width={width()}
          diagram={wide() && map()}
          picked={picked}
          selected={adding() ? null : current()[0]?.envId ?? null}
          onSelect={(envId) => {
            if (!adding() && envId === current()[0]?.envId) return;
            targetRow.set(null);
            props.onSelect(envId);
          }}
        />
      </If>
      <If when={!picked() && props.cloud.length > 0}>
        <SettingGroup label={t("machines.inAccount")} testID="env-account-group">
          <Each of={props.cloud} key={(env) => env.envId}>
            {(env) => <CloudRow env={env()} availability={props.relayAvailability.get(env().envId)} />}
          </Each>
        </SettingGroup>
      </If>
      <If when={!adding() && !picked()}>
        <Each of={current()} key={(env) => env.envId}>{(env) => <MachineDetail env={env()} directory={directory} />}</Each>
      </If>
    </View>
  );
}
