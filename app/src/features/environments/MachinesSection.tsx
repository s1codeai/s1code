import { computed, signal, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import type { ConnectEnvironmentView, EnvironmentView } from "../../store/types";
import { SettingGroup } from "../../ui/Setting";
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
  children?: JSX.Element;
}) {
  const width = signal(0);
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
    if (target === addMachineEntry.id) show();
  });
  return (
    <View onLayout={({ bounds }) => width.set(bounds.size.width)} class="pt-5">
      <MachineMap
        machines={ordered()}
        directory={directory}
        refresh={refreshAccess}
        width={width()}
        selected={current()[0]?.envId ?? null}
        adding={adding() || !ordered().length}
        onSelect={(envId) => {
          if (!adding() && envId === current()[0]?.envId) return;
          targetRow.set(null);
          props.onSelect(envId);
        }}
        onAdd={() => {
          if (adding()) return show();
          lightRow(addMachineEntry.id);
          leaveRow(addMachineEntry.id);
        }}
      />
      <If when={props.cloud.length > 0}>
        <SettingGroup label={t("machines.inAccount")} testID="env-account-group">
          <Each of={props.cloud} key={(env) => env.envId}>
            {(env) => <CloudRow env={env()} availability={props.relayAvailability.get(env().envId)} />}
          </Each>
        </SettingGroup>
      </If>
      <View class="relative">
        <View ref={(view) => { heading = view; }} class="pointer-events-none absolute inset-x-0 top-0 h-18" />
        <If when={adding() || !ordered().length} else={
          <Each of={current()} key={(env) => env.envId}>{(env) => <MachineDetail env={env()} directory={directory} />}</Each>
        }>
          <Target entry={addMachineEntry}><AddMachine /></Target>
        </If>
      </View>
      {props.children}
    </View>
  );
}
