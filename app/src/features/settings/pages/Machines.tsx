import { View } from "nsh";
import { t } from "nsh/i18n";
import { environments, localEnvironment } from "../../../store/session";
import { SettingGroup, SettingsHeader } from "../../../ui/Setting";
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
  ...machineRows(),
  ...(localEnvironmentAvailable() ? [localEnvironmentEntry] : []),
];

export function MachinesPage() {
  const cloud = useCloudEnvironments();
  const relayAvailability = useRelayAvailability(cloud.loaded, cloud.notAdded);
  return (
    <View testID="settings-page-machines">
      <SettingsHeader title={t("settings.page.machines")} trailing={<><FleetUpdateButton /><ConnectButton list={cloud.loaded()} /></>} />
      <MachinesSection
        machines={environments()}
        cloud={cloud.notAdded()}
        relayAvailability={relayAvailability()}
        selected={settingsTarget()}
        onSelect={setSettingsTarget}
      >
        <If when={!localEnvironment() && localEnvironmentAvailable()}>
          <SettingGroup label={t("env.map.thisApp")}><LocalEnvironmentRow /></SettingGroup>
        </If>
      </MachinesSection>
    </View>
  );
}
