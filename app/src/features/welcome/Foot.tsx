import { View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { connectConfigured } from "../../shared/connectConfig";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { LandingPeek } from "../../ui/Landing";
import { Spinner } from "../../ui/motion";
import { errorStatus, StatusLine } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { signedIn, signIn, signInError } from "../environments/accountState";
import { openAddMachineBy, sshAvailable } from "../environments/actions";
import type { Machine } from "./model";

const single: Record<Machine["state"], (name: string) => string> = {
  online: (name) => t("welcome.foot.joined", { name }),
  adding: (name) => t("welcome.foot.adding", { name }),
  offline: (name) => t("welcome.foot.away", { name }),
  pending: (name) => t("welcome.foot.pending", { name }),
  denied: (name) => t("welcome.foot.denied", { name }),
};

const hints: Record<string, () => string> = {
  connect: () => t("welcome.foot.connectHint"),
  pair: () => sshAvailable() ? t("welcome.foot.sshHint") : t("welcome.foot.pairHint"),
};

export function WelcomeFoot(props: { machines: Machine[]; hover: string | null; onPeek: (id: string | null) => void; onManage: () => void }) {
  const only = () => (props.machines.length === 1 ? props.machines[0] : undefined);
  const words = () => {
    const machine = only();
    if (machine) return single[machine.state](machine.name);
    return props.machines.length > 1 ? tn("welcome.foot.joinedSeveral", props.machines.length) : t("welcome.foot.solo");
  };
  const busy = () => only()?.state === "adding" || only()?.state === "pending";
  const hint = () => (props.hover ? hints[props.hover]?.() : undefined);
  return (
    <If when={signedIn() || props.machines.length > 0} else={
      <>
        <View class="-ml-2.5 shrink-0 flex-row items-center gap-1">
          <If when={connectConfigured()}>
            <LandingPeek id="connect" onPeek={props.onPeek}>
              <Button icon="cloud" quiet="3" label={t("connect.signInTitle")} busy={signIn.busy()} disabled={signIn.busy()} testID="welcome-connect"
                onPress={() => void signIn()} />
            </LandingPeek>
          </If>
          <LandingPeek id="pair" onPeek={props.onPeek}>
            <Button quiet="4" label={sshAvailable() ? t("welcome.foot.ssh") : t("welcome.foot.pair")} labels={[t("welcome.foot.ssh"), t("welcome.foot.pair")]} testID="welcome-pair"
              onPress={() => openAddMachineBy(sshAvailable() ? "ssh" : "link")} />
          </LandingPeek>
        </View>
        <View class="ml-3 min-w-0 shrink">
          <StatusLine status={errorStatus(signInError(), { testID: "welcome-connect-error" })} hint={hint()} testID="welcome-foot-hint" />
        </View>
      </>
    }>
      <View class="min-w-0 shrink flex-row items-center gap-2 pr-2">
        <If when={!busy()} else={<Spinner />}><Icon name="cloud" size={14} tone="3" /></If>
        <Txt tone="2" lines={1} shrink testID="welcome-foot-state">{words()}</Txt>
      </View>
      <Button quiet="3" label={t("welcome.foot.manage")} testID="welcome-manage" onPress={props.onManage} />
    </If>
  );
}
