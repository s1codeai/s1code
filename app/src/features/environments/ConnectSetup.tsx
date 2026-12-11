import { resource, signal, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { json, persisted } from "../../lib/persisted";
import { task, watch } from "../../lib/reactive";
import { connectHost, linkConnectHost, listConnectEnvironments, setConnectApproval } from "../../store/connect";
import { environmentOf, LOCAL } from "../../store/session";
import { Button } from "../../ui/Button";
import { Checkbox } from "../../ui/Checkbox";
import { Dialog } from "../../ui/Dialog";
import { SettingCard, SettingRow } from "../../ui/Setting";
import { Switch } from "../../ui/Switch";
import { showToast } from "../../ui/Toast";
import { Txt } from "../../ui/Txt";
import { StatusLine } from "../../ui/Status";
import { openAccount } from "./Account";
import { dismissFreshSignIn, freshSignIn } from "./accountState";
import { type LinkFailure, linkFailureStatus, TunnelLimitNotice } from "./TunnelUsage";

type Step = "publish" | "devices";

const optedOut = persisted<string[]>("connect.setupOptOut", [], json((data) =>
  Array.isArray(data) && data.every((item) => typeof item === "string") ? data : undefined, []));

export function ConnectSetupDialog() {
  const step = signal<Step | null>(null);
  const publish = signal(true);
  const approval = signal(false);
  const hide = signal(false);
  const failure = signal<LinkFailure | null>(null);
  watch(freshSignIn, (name) => {
    if (name === null || optedOut().includes(name)) {
      step.set(null);
      return;
    }
    failure.set(null);
    connectHost(LOCAL).then((host) => {
      const linkable = !host.error && host.canLink && (host.tunnel ?? "unlinked") === "unlinked";
      step.set(linkable ? "publish" : "devices");
    }).catch(() => step.set("devices"));
  });
  const machines = resource(() => (step() === "devices" ? 1 : null), (open) =>
    open === null ? Promise.resolve(null) : listConnectEnvironments());
  const others = () => (machines.loading() ? undefined : machines())?.environments.filter((env) => !env.currentHost) ?? [];
  const close = () => {
    const name = untracked(freshSignIn);
    if (hide() && name !== null) optedOut.set([...optedOut().filter((item) => item !== name), name]);
    step.set(null);
    dismissFreshSignIn();
  };
  const enable = task(async () => {
    failure.set(null);
    if (publish()) {
      const linked = await linkConnectHost(LOCAL);
      if (linked.error) {
        failure.set({ code: linked.error });
        return;
      }
      if (approval()) {
        const policy = await setConnectApproval(LOCAL, true);
        if (policy.error) {
          failure.set({ code: policy.error });
          return;
        }
      }
      showToast(() => t("connect.setup.enabled"), { tone: "success" });
    }
    step.set("devices");
  });
  return (
    <Dialog
      testID="connect-setup"
      open={step() !== null}
      title={t("connect.setup.title")}
      dismissLabel={step() === "publish" ? t("connect.setup.notNow") : t("connect.setup.done")}
      dismissTestID={step() === "publish" ? "connect-setup-later" : "connect-setup-done"}
      onOpen={() => {}}
      onOpenChange={(open) => {
        if (!open) close();
      }}
      status={
        <If when={linkFailureStatus(failure(), { testID: "connect-setup-error" })} else={
          <>
            <Checkbox testID="connect-setup-hide" label={t("connect.setup.dontShow")} checked={hide()} onChange={hide.set} />
            <Txt size="small" tone="3">{t("connect.setup.dontShow")}</Txt>
          </>
        }>
          {(status) => <StatusLine status={status()} />}
        </If>
      }
      actions={
        <If when={step() === "publish"}>
          <Button variant="solid" label={t("connect.setup.continue")} busy={enable.busy()} disabled={enable.busy()} onPress={() => void enable()} testID="connect-setup-continue" />
        </If>
      }
    >
      <View class="gap-3">
        <Txt size="small" tone="3">{t("connect.setup.hint")}</Txt>
        <If when={step() === "publish"}>
          <SettingCard>
            <SettingRow title={t("connect.setup.publish")} description={t("connect.setup.publishHint")}>
              <Switch testID="connect-setup-publish" label={t("connect.setup.publish")} checked={publish()} onChange={publish.set} />
            </SettingRow>
            <SettingRow title={t("connect.requireApproval")} description={t("connect.requireApprovalHint")}>
              <Switch testID="connect-setup-approval" label={t("connect.requireApproval")} checked={approval()} disabled={!publish()} onChange={approval.set} />
            </SettingRow>
          </SettingCard>
        </If>
        <If when={step() === "devices"}>
          <SettingCard>
            <If when={others().length > 0} else={<SettingRow title={machines.loading() ? t("sharing.loading") : t("connect.setup.noOthers")} />}>
              <Each of={others()} key={(env) => env.envId}>
                {(env) => (
                  <SettingRow testID={`connect-setup-env-${env().envId}`} title={env().label}>
                    <Txt size="small" tone="3">{env().paired || environmentOf(env().envId) ? t("connect.added") : t("connect.adding")}</Txt>
                  </SettingRow>
                )}
              </Each>
            </If>
          </SettingCard>
        </If>
        <TunnelLimitNotice failure={failure()} onManage={openAccount} />
      </View>
    </Dialog>
  );
}
