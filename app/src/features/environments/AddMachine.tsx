import { View } from "nsh";
import { t } from "nsh/i18n";
import { connectConfigured } from "../../shared/connectConfig";
import { CopyButton } from "../../shared/CopyButton";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { SettingGroup, SettingRow, RowArrow } from "../../ui/Setting";
import { Txt } from "../../ui/Txt";
import { awaitMachine, HostRequests } from "./Account";
import { accountName, signedIn, signIn } from "./accountState";
import { openPairDialog, openSshDialog, sshAvailable } from "./actions";
import { refreshCloudEnvironments } from "./CloudRows";

const command = () => {
  const name = accountName();
  return `s1-daemon connect --for ${signedIn() && name.includes("@") ? name : "you@example.com"}`;
};

function SignIn(props: { testID: string }) {
  return <Button variant="outline" label={t("connect.signIn")} busy={signIn.busy()} disabled={signIn.busy()} onPress={() => void signIn()} testID={props.testID} />;
}

export function AddMachine() {
  awaitMachine();
  return (
    <View testID="add-machine">
      <SettingGroup label={t("machines.whatToAdd")}>
        <If when={connectConfigured()}>
          <SettingRow title={t("machines.addComputer")} description={t("machines.addComputerHint")} leading={<Icon name="laptop" size={16} tone="3" />} testID="add-machine-computer">
            <If when={signedIn()} else={<SignIn testID="add-machine-sign-in" />}>
              <Button variant="outline" label={t("connect.checkAgain")} onPress={refreshCloudEnvironments} testID="add-machine-check" />
            </If>
          </SettingRow>
        </If>
        <SettingRow title={t("machines.addLink")} description={t("machines.addLinkHint")} leading={<Icon name="web" size={16} tone="3" />} onPress={openPairDialog} testID="add-machine-link">
          <RowArrow />
        </SettingRow>
        <If when={sshAvailable()}>
          <SettingRow title={t("machines.addSsh")} description={t("machines.addSshHint")} leading={<Icon name="terminal" size={16} tone="3" />} onPress={openSshDialog} testID="add-machine-ssh">
            <RowArrow />
          </SettingRow>
        </If>
        <If when={connectConfigured()}>
          <SettingRow title={t("machines.addServer")} description={signedIn() ? undefined : t("machines.addServerSignIn")} leading={<Icon name="terminal" size={16} tone="3" />}
            detail={signedIn() ? <Txt size="code" tone="3" lines={1}>{command()}</Txt> : undefined} testID="add-machine-server">
            <If when={signedIn()} else={<SignIn testID="add-machine-server-sign-in" />}>
              <CopyButton variant="outline" label={t("settings.env.copy")} text={command} />
            </If>
          </SettingRow>
        </If>
      </SettingGroup>
      <View class="pt-4"><HostRequests /></View>
    </View>
  );
}
