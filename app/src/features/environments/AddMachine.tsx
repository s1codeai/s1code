import { batch, View } from "nsh";
import { setSettingsOpen } from "../../shared/dialogs";
import { leaveRow, openSettingEntry } from "../settings/navigation";
import { t } from "nsh/i18n";
import { connectConfigured } from "../../shared/connectConfig";
import { CopyButton } from "../../shared/CopyButton";
import { localEnvironment, localOnline } from "../../store/session";
import { Button } from "../../ui/Button";
import { Glyph } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import { SettingGroup, SettingRow, RowArrow } from "../../ui/Setting";
import { Txt } from "../../ui/Txt";
import { settingText } from "../settings/rows";
import { awaitMachine, HostRequests } from "./Account";
import { accountName, signedIn, signIn } from "./accountState";
import { openPairDialog, openSshDialog, sshAvailable } from "./actions";
import { refreshCloudEnvironments } from "./CloudRows";
import { openComputerInvite } from "./ComputerInvite";
import { localEnvironmentAvailable } from "./LocalEnvironment";

export const addMachineEntry = settingText("machines.add", {
  aliases: ["machines.join", "machines.addLink", ...(sshAvailable() ? ["machines.addSsh", "machines.invite"] : []), "machines.addComputer", "machines.addServer"],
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
  const desktop = () => localEnvironmentAvailable() && !!localEnvironment();
  return (
    <View testID="add-machine">
      <SettingGroup label={desktop() ? t("machines.connectComputers") : t("machines.whatToAdd")}>
        <If when={desktop()}>
          <SettingRow title={t("machines.invite")} description={t("machines.inviteHint")} leading={<Icon name="laptop" size={16} tone="3" />}
            disabled={!localOnline()} onPress={openComputerInvite} testID="add-machine-invite">
            <RowArrow />
          </SettingRow>
        </If>
        <SettingRow title={t("machines.join")} description={desktop() ? t("machines.joinHint") : t("machines.addLinkHint")} leading={<Icon name="web" size={16} tone="3" />} onPress={openPairDialog} testID="add-machine-link">
          <RowArrow />
        </SettingRow>
      </SettingGroup>
      <If when={sshAvailable() || connectConfigured()}>
      <SettingGroup label={t("machines.otherWays")}>
        <If when={sshAvailable()}>
          <SettingRow title={t("machines.addSsh")} description={t("machines.addSshHint")} leading={<Icon name="terminal" size={16} tone="3" />} onPress={openSshDialog} testID="add-machine-ssh">
            <RowArrow />
          </SettingRow>
        </If>
        <If when={connectConfigured()}>
          <If when={signedIn()} else={
            <SettingRow title={t("connect.title")} description={t("machines.addWithAccount")} leading={<Icon name="cloud" size={16} tone="3" />}
              disabled={signIn.busy()} onPress={() => void signIn()} testID="add-machine-sign-in">
              <If when={signIn.busy()} else={<RowArrow />}><Glyph kind="spin" /></If>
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
      </If>
      <View class="px-3 pt-2"><Txt size="small" tone="3">{sshAvailable() ? t("machines.addDirection") : t("machines.webDirection")}</Txt></View>
      <View class="pt-4"><HostRequests /></View>
    </View>
  );
}
