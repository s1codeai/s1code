import { View } from "nsh";
import { t } from "nsh/i18n";
import { environmentOf, environments, localEnvironment } from "../../../store/session";
import { SettingGroup } from "../../../ui/Setting";
import { accessRows } from "../../environments/Access";
import { accountMachines, machinesNotAdded, useAccountMachines } from "../../environments/accountMachines";
import { ConnectButton, useMachinesRequests } from "../../environments/Account";
import { connectionRows } from "../../environments/Connections";
import { peerRow } from "../../environments/LinkedMachines";
import { localEnvironmentAvailable, localEnvironmentEntry, LocalEnvironmentRow } from "../../environments/LocalEnvironment";
import { machineEntry, machineRows } from "../../environments/MachineDetail";
import { addMachineEntry, MachinesSection } from "../../environments/MachinesSection";
import { useRelayAvailability } from "../../environments/map/relayAvailability";
import { setSettingsTarget, settingsTarget } from "../../environments/target";
import { FleetUpdateButton } from "../../updates/SettingsUpdates";

export const machinesRows = () => [
  addMachineEntry,
  ...environments().map(machineEntry),
  ...connectionRows(settingsTarget()),
  ...accessRows(settingsTarget()),
  ...(environments().length > 1 ? [peerRow] : []),
  ...machineRows(environmentOf(settingsTarget())),
  ...(localEnvironmentAvailable() ? [localEnvironmentEntry] : []),
];

export function MachinesPage() {
  useAccountMachines();
  const requests = useMachinesRequests(setSettingsTarget);
  const machines = () => environments().filter((env) => env.serverVersion != null || !requests.covers(env.envId));
  const relayAvailability = useRelayAvailability(accountMachines, machinesNotAdded);
  return (
    <View testID="settings-page-machines">
      <MachinesSection
        actions={<FleetUpdateButton />}
        account={<ConnectButton list={accountMachines()} />}
        machines={machines()}
        cloud={machinesNotAdded()}
        requests={requests}
        relayAvailability={relayAvailability()}
        selected={settingsTarget()}
        onSelect={setSettingsTarget}
      >
        <If when={localEnvironmentAvailable() && !localEnvironment()}>
          <SettingGroup label={t("ways.hereLabel")}><LocalEnvironmentRow /></SettingGroup>
        </If>
      </MachinesSection>
    </View>
  );
}
