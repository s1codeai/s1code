import { resource, signal, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { devicePreference, strings } from "../../lib/persisted";
import { persist } from "../../shared/feedback";
import { latest, task, watch } from "../../lib/reactive";
import { connectHost, linkConnectHost, listConnectEnvironments, withDeviceApproval } from "../../store/connect";
import { environmentOf, LOCAL } from "../../store/session";
import { Button } from "../../ui/Button";
import { Checkbox } from "../../ui/Checkbox";
import { Dialog } from "../../ui/Dialog";
import { SettingCard, SettingRow } from "../../ui/Setting";
import { Switch } from "../../ui/Switch";
import { Txt } from "../../ui/Txt";
import { StatusLine, warningStatus } from "../../ui/Status";
import { openAccount } from "./Account";
import { dismissFreshSignIn, freshSignIn } from "./accountState";
import { type LinkFailure, linkFailureStatus, TunnelLimitNotice } from "./TunnelUsage";

type Step = "publish" | "devices";

const optedOut = devicePreference<string[]>("connect.setupOptOut", [], strings);

export function ConnectSetupDialog() {
  const step = signal<Step | null>(null);
  const publish = signal(true);
  const approval = signal(false);
  const locked = signal(false);
  const approvalChanged = signal(false);
  const check = latest();
  const hide = signal(false);
  const failure = signal<LinkFailure | null>(null);
  const status = () => approvalChanged()
    ? warningStatus(t("connect.setup.approvalChanged"), { testID: "connect-setup-error" })
    : linkFailureStatus(failure(), { testID: "connect-setup-error" });
  watch(freshSignIn, (name) => {
    const current = check();
    step.set(null);
    if (name === null || optedOut().includes(name)) return;
    failure.set(null);
    approvalChanged.set(false);
    publish.set(true);
    hide.set(false);
    connectHost(LOCAL).then((host) => {
      if (!current()) return;
      approval.set(host.requireApproval);
      locked.set(host.requireApproval || !host.canChangePolicy);
      step.set(!host.error && host.canLink && host.tunnel === "unlinked" ? "publish" : "devices");
    }).catch(() => { if (current()) step.set("devices"); });
    return () => { check(); };
  });
  const machines = resource(() => (step() === "devices" ? 1 : null), (open) =>
    open === null ? Promise.resolve(null) : listConnectEnvironments());
  const others = () => (machines.loading() ? undefined : machines())?.environments.filter((env) => !env.currentHost) ?? [];
  const close = () => {
    const name = untracked(freshSignIn);
    if (hide() && name !== null) persist(optedOut.update((items) => [...items.filter((item) => item !== name), name]));
    step.set(null);
    dismissFreshSignIn();
  };
  const enable = task(async () => {
    const name = freshSignIn();
    if (name === null || step() !== "publish") return;
    failure.set(null);
    approvalChanged.set(false);
    if (publish()) {
      const host = await connectHost(LOCAL).catch(() => null);
      if (freshSignIn() !== name) return;
      if (!host || host.error) {
        failure.set({ code: host?.error ?? null });
        return;
      }
      if (host.tunnel !== "unlinked") {
        step.set("devices");
        return;
      }
      const enableApproval = approval() && !host.requireApproval;
      if (!host.canLink || (enableApproval && !host.canChangePolicy)) {
        failure.set({ code: "insufficientScope" });
        return;
      }
      if (enableApproval && locked()) {
        locked.set(false);
        approvalChanged.set(true);
        return;
      }
      const result = await withDeviceApproval(LOCAL, enableApproval, (envId) => {
        if (freshSignIn() !== name) throw new Error("The account changed during setup");
        return linkConnectHost(envId);
      }).catch(() => null);
      if (freshSignIn() !== name) return;
      if (!result || result.error) {
        failure.set({ code: result?.error ?? null });
        return;
      }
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
      busy={enable.busy()}
      onOpenChange={(open) => {
        if (!open) close();
      }}
      status={
        <If when={status()} else={
          <Checkbox testID="connect-setup-hide" label={t("connect.setup.dontShow")} checked={hide()} disabled={enable.busy()} onChange={hide.set}>
            <Txt size="small" tone="3" shrink>{t("connect.setup.dontShow")}</Txt>
          </Checkbox>
        }>
          {(message) => <StatusLine status={message()} multiline />}
        </If>
      }
      actions={
        <If when={step() === "publish"}>
          <Button variant="solid" label={publish() ? t("connect.setup.publish") : t("connect.setup.continue")} busy={enable.busy()} disabled={enable.busy()} onPress={() => void enable()} testID="connect-setup-continue" />
        </If>
      }
    >
      <View class="gap-3">
        <Txt size="small" tone="3">{t("connect.setup.hint")}</Txt>
        <If when={step() === "publish"}>
          <SettingCard>
            <SettingRow title={t("connect.setup.publish")} description={t("connect.setup.publishHint")}>
              <Switch testID="connect-setup-publish" label={t("connect.setup.publish")} checked={publish()} disabled={enable.busy()} onChange={publish.set} />
            </SettingRow>
            <SettingRow title={t("connect.requireApproval")} description={t("connect.requireApprovalHint")}>
              <Switch testID="connect-setup-approval" label={t("connect.requireApproval")} checked={approval()} disabled={enable.busy() || !publish() || locked()} onChange={approval.set} />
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
