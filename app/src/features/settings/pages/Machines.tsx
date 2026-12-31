import { View } from "nsh";
import { environmentOf, environments, localEnvironment } from "../../../store/session";
import { accessRows } from "../../environments/Access";
import { accountMachines, machinesNotAdded, useAccountMachines } from "../../environments/accountMachines";
import { ConnectButton, useMachinesRequests } from "../../environments/Account";
import { connectionRows } from "../../environments/Connections";
import { agentRows } from "../../environments/AgentAccess";
import { localEnvironmentAvailable, localEnvironmentEntry } from "../../environments/LocalEnvironment";
import { machineEntry, machineRows } from "../../environments/MachineDetail";
import { addMachineEntry, MachinesSection } from "../../environments/MachinesSection";
import { useRelayAvailability } from "../../environments/map/relayAvailability";
import { ComputerRole, sharingRows } from "../../environments/Sharing";
import { setSettingsTarget, settingsTarget } from "../../environments/target";
import { FleetUpdateButton } from "../../updates/SettingsUpdates";

export const machinesRows = () => [
  addMachineEntry,
  ...environments().map(machineEntry),
  ...connectionRows(settingsTarget()),
  ...accessRows(settingsTarget()),
  ...agentRows(),
  ...sharingRows(),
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
          <ComputerRole />
        </If>
      </MachinesSection>
    </View>
  );
}
