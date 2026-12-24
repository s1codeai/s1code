import { batch, View } from "nsh";
import { setSettingsOpen } from "../../shared/dialogs";
import { leaveRow, openSettingEntry } from "../settings/navigation";
import { t } from "nsh/i18n";
import { connectConfigured } from "../../shared/connectConfig";
import { CopyButton } from "../../shared/CopyButton";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { SettingGroup, SettingRow, RowArrow } from "../../ui/Setting";
import { Txt } from "../../ui/Txt";
import { settingText } from "../settings/rows";
import { awaitMachine, HostRequests } from "./Account";
import { accountName, signedIn, signIn } from "./accountState";
import { openPairDialog, openSshDialog, sshAvailable } from "./actions";
import { refreshCloudEnvironments } from "./CloudRows";

export const addMachineEntry = settingText("machines.add", {
  aliases: ["machines.addLink", ...(sshAvailable() ? ["machines.addSsh"] : []), "machines.addComputer", "machines.addServer"],
});

export function openAddMachine() {
  batch(() => {
    openSettingEntry("machines", addMachineEntry);
    leaveRow(addMachineEntry.id);
    setSettingsOpen(true);
  });
}

const command = () => {
  const name = accountName();
  return `s1-daemon connect --for ${signedIn() && name.includes("@") ? name : "you@example.com"}`;
};

export function AddMachine() {
  awaitMachine();
  return (
    <View testID="add-machine">
      <SettingGroup label={t("machines.whatToAdd")}>
        <SettingRow title={t("machines.addLink")} description={t("machines.addLinkHint")} leading={<Icon name="web" size={16} tone="3" />} onPress={openPairDialog} testID="add-machine-link">
          <RowArrow />
        </SettingRow>
        <If when={sshAvailable()}>
          <SettingRow title={t("machines.addSsh")} description={t("machines.addSshHint")} leading={<Icon name="terminal" size={16} tone="3" />} onPress={openSshDialog} testID="add-machine-ssh">
            <RowArrow />
          </SettingRow>
        </If>
        <If when={connectConfigured()}>
          <If when={signedIn()} else={
            <SettingRow title={t("connect.title")} description={t("machines.addWithAccount")} leading={<Icon name="cloud" size={16} tone="3" />}
              disabled={signIn.busy()} onPress={() => void signIn()} testID="add-machine-sign-in">
              <RowArrow />
            </SettingRow>
          }>
            <SettingRow title={t("machines.addComputer")} description={t("machines.addComputerHint")} leading={<Icon name="laptop" size={16} tone="3" />} testID="add-machine-computer">
              <Button variant="outline" label={t("connect.checkAgain")} onPress={refreshCloudEnvironments} testID="add-machine-check" />
            </SettingRow>
            <SettingRow title={t("machines.addServer")} leading={<Icon name="terminal" size={16} tone="3" />}
              detail={<Txt size="code" tone="3">{command()}</Txt>} testID="add-machine-server">
              <CopyButton variant="outline" label={t("settings.env.copy")} text={command} />
            </SettingRow>
          </If>
        </If>
      </SettingGroup>
      <View class="px-3 pt-2"><Txt size="small" tone="3">{t("machines.addDirection")}</Txt></View>
      <View class="pt-4"><HostRequests /></View>
    </View>
  );
}
