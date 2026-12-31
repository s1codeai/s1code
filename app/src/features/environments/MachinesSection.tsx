import { computed, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import type { ConnectEnvironmentView, EnvironmentView } from "../../store/types";
import { Button } from "../../ui/Button";
import { isNarrow } from "../../ui/layout";
import { Segmented } from "../../ui/Segmented";
import { SettingGroup, SettingsHeader } from "../../ui/Setting";
import { SkeletonRows } from "../../ui/Skeleton";
import { targetRow } from "../settings/navigation";
import { settingText, Target } from "../settings/rows";
import { accessRevision, refreshAccess } from "./accessRevision";
import { type HostRequests, HostRequestRows } from "./Account";
import { openAddMachine } from "./actions";
import { CloudRow } from "./CloudRow";
import { MachineDetail } from "./MachineDetail";
import { accountWaiting } from "./accountMachines";
import { usePeerLists } from "./map/peerLines";
import { MachineMap } from "./map/MachineMap";
import type { RelayAvailability } from "./map/relayAvailability";

export const addMachineEntry = settingText("machines.add", {
  aliases: ["route.ssh", "remote.pair.link"], keywords: ["pair", "server", "remote", "computer", "vps"], run: openAddMachine,
});

export function MachinesSection(props: {
  machines: EnvironmentView[];
  cloud: ConnectEnvironmentView[];
  requests?: HostRequests;
  relayAvailability: ReadonlyMap<string, RelayAvailability>;
  selected: string;
  onSelect: (envId: string) => void;
  actions?: JSX.Element;
  account?: JSX.Element;
  children?: JSX.Element;
}) {
  const width = signal(0);
  const map = signal(true);
  const picked = signal<string | null>(null);
  const wide = () => width() >= 560;
  const cloud = () => props.cloud.filter((env) => !props.requests?.covers(env.envId));
  const ordered = computed(() => {
    const rank = (env: EnvironmentView) => env.kind === "local" ? 0 : Number(!env.pinned) + 1;
    return [...props.machines].sort((a, b) => rank(a) - rank(b));
  });
  const directory = usePeerLists(ordered, accessRevision);
  const current = computed(() => {
    const env = ordered().find((entry) => entry.envId === props.selected) ?? ordered()[0];
    return env ? [env] : [];
  });
  watch(targetRow, (target) => { if (target) picked.set(null); });
  return (
    <View onLayout={({ bounds }) => width.set(bounds.size.width)}>
      <SettingsHeader title={t("settings.page.machines")} titleTrailing={<>
        <If when={wide() && ordered().length > 1}>
          <Segmented<"map" | "list"> label={t("map.view")} value={map() ? "map" : "list"}
            options={[
              { value: "map", label: t("map.graph"), testID: "env-map-graph" },
              { value: "list", label: t("map.list"), testID: "env-map-list" },
            ]} onChange={(value) => map.set(value === "map")} />
        </If>
        <If when={isNarrow()}>{props.account}</If>
      </>} trailing={<>
        {props.actions}
        <If when={!isNarrow()}>{props.account}</If>
        <Target entry={addMachineEntry}>
          <Button label={t("machines.add")} variant="outline" icon="plus" testID="machines-add" onPress={openAddMachine} />
        </Target>
      </>} />
      {props.children}
      <If when={ordered().length > 1}>
        <MachineMap
          machines={ordered()}
          directory={directory}
          refresh={refreshAccess}
          width={width()}
          diagram={wide() && map()}
          picked={picked}
          selected={current()[0]?.envId ?? null}
          onSelect={(envId) => {
            if (envId === current()[0]?.envId) return;
            targetRow.set(null);
            props.onSelect(envId);
          }}
        />
      </If>
      <If when={!picked() && (cloud().length > 0 || (props.requests?.visible().length ?? 0) > 0 || accountWaiting())}>
        <SettingGroup label={t("machines.inAccount")} testID="env-account-group">
          <If when={props.requests}>{(requests) => <HostRequestRows requests={requests()} />}</If>
          <If when={accountWaiting()}><SkeletonRows look="setting" count={1} label={t("machines.inAccount")} testID="env-account-loading" /></If>
          <Each of={cloud()} key={(env) => env.envId}>
            {(env) => <CloudRow env={env()} availability={props.relayAvailability.get(env().envId)} />}
          </Each>
        </SettingGroup>
      </If>
      <If when={!picked()}>
        <Each of={current()} key={(env) => env.envId}>{(env) => <MachineDetail env={env()} directory={directory} />}</Each>
      </If>
    </View>
  );
}
