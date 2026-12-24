import { View } from "nsh";
import { t } from "nsh/i18n";
import { environmentOf, environments } from "../../../store/session";
import { SettingGroup } from "../../../ui/Setting";
import { addMachineEntry } from "../../environments/AddMachine";
import { accessRows } from "../../environments/Access";
import { ConnectButton } from "../../environments/Account";
import { useCloudEnvironments } from "../../environments/CloudRows";
import { localEnvironmentAvailable, localEnvironmentEntry, LocalEnvironmentRow } from "../../environments/LocalEnvironment";
import { machineEntry, machineRows } from "../../environments/MachineDetail";
import { MachinesSection } from "../../environments/MachinesSection";
import { useRelayAvailability } from "../../environments/map/relayAvailability";
import { setSettingsTarget, settingsTarget } from "../../environments/target";
import { FleetUpdateButton } from "../../updates/SettingsUpdates";

export const machinesRows = () => [
  addMachineEntry,
  ...environments().map(machineEntry),
  ...accessRows(settingsTarget()),
  ...machineRows(environmentOf(settingsTarget())),
  ...(localEnvironmentAvailable() ? [localEnvironmentEntry] : []),
];

export function MachinesPage() {
  const cloud = useCloudEnvironments();
  const relayAvailability = useRelayAvailability(cloud.loaded, cloud.notAdded);
  return (
    <View testID="settings-page-machines">
      <MachinesSection
        actions={<><FleetUpdateButton /><ConnectButton list={cloud.loaded()} /></>}
        machines={environments()}
        cloud={cloud.notAdded()}
        relayAvailability={relayAvailability()}
        selected={settingsTarget()}
        onSelect={setSettingsTarget}
      >
        <If when={localEnvironmentAvailable()}>
          <SettingGroup label={t("env.map.thisApp")}><LocalEnvironmentRow /></SettingGroup>
        </If>
      </MachinesSection>
    </View>
  );
}
