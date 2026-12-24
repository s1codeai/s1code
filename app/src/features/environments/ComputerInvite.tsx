import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatWholeSeconds } from "../../i18n/format";
import { task, watch } from "../../lib/reactive";
import { failureText } from "../../shared/failures";
import { noticeFailed, pairedNotice } from "../../shared/notices";
import { hostAccess, inviteComputer, revokePairingLink, setTailnetAccess, waitForComputer } from "../../store/environments";
import { environmentOf, LOCAL } from "../../store/session";
import type { ActionResult, HostAccessView, IssuedPairingLink } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { StatusLine, busyStatus, errorStatus } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { openMachine, openSetting } from "../settings/navigation";
import { finishComputerSetup } from "../welcome/visit";
import { refreshAccess } from "./Access";
import { EndpointShare, followInvite, linkClock, OtherEndpoints } from "./PairingInvite";

const visible = signal(false);

export function openComputerInvite() {
  visible.set(true);
}

export function openSharingSettings() {
  openMachine(LOCAL);
  openSetting("machines", "sharing.network");
}

function invitationResult(answer: ActionResult) {
  if (!answer.ok && answer.code === "alreadyExists") return t("machines.returnKnown");
  if (!answer.ok) return t("machines.returnFailed") + " " + failureText(answer.code);
  if (!answer.id) return t("machines.otherOnly");
  return t("machines.bothConnected", { name: environmentOf(answer.id)?.label ?? t("env.remote") });
}

export function ComputerInviteHost() {
  const link = signal<IssuedPairingLink | null>(null);
  const access = signal<HostAccessView | null>(null);
  const error = signal<string | null>(null);
  const result = signal<ActionResult | null>(null);
  const now = linkClock(() => link()?.expiresAt ?? 0);
  const remaining = () => (link()?.expiresAt ?? 0) - now();
  const active = computed(() => remaining() > 0 && !result() ? link() : null);
  const { unavailable, problem } = followInvite(LOCAL, () => visible() ? active()?.id ?? undefined : undefined, refreshAccess);
  const receive = async (id: string) => {
    const answer = await waitForComputer(id).catch((): ActionResult => ({ ok: false }));
    if (link()?.id !== id) return;
    refreshAccess();
    result.set(answer);
    if (answer.ok && answer.id) finishComputerSetup();
    if (visible() || remaining() <= 0) return;
    const env = answer.id;
    if (answer.ok && env) pairedNotice(environmentOf(env)?.label ?? t("env.remote"), () => openMachine(env));
    else if (!answer.ok && answer.code !== "permissionExpired") noticeFailed(() => t("machines.returnFailed"));
  };
  const issue = task(async (enable = false) => {
    error.set(null);
    result.set(null);
    link.set(null);
    access.set(null);
    try {
      if (enable) {
        const changed = await setTailnetAccess(true);
        refreshAccess();
        if (!changed.ok) return error.set(failureText(changed.code));
      }
      const view = await hostAccess(LOCAL);
      if (view.error) return error.set(failureText(view.error));
      access.set(view);
      if (!view.computerOrigin) return;
      const next = await inviteComputer();
      if (next.error || !next.id) return error.set(failureText(next.error));
      link.set(next);
      refreshAccess();
      void receive(next.id);
    } catch {
      error.set(failureText(null));
    }
  });
  watch(visible, (open) => {
    if (open && !active()) void issue();
  });
  const revoke = task(async () => {
    const id = active()?.id;
    if (!id) return;
    const removed = await revokePairingLink(LOCAL, id).catch(() => null);
    if (!removed?.ok) return error.set(failureText(removed?.code));
    link.set(null);
    refreshAccess();
    visible.set(false);
  });
  const sharing = () => {
    visible.set(false);
    openSharingSettings();
  };
  const expired = () => result()?.code === "permissionExpired" || (!!link() && !result() && remaining() <= 0);
  const needsSetup = () => !!access() && !access()?.computerOrigin && !link();
  const status = () => {
    if (issue.busy()) return busyStatus(t("machines.preparing"));
    if (active() && unavailable()) return busyStatus(t("machines.connectingBoth"));
    return errorStatus(error() ?? problem(), { testID: "computer-invite-error" });
  };
  return (
    <Dialog open={visible()} title={t("machines.invite")} testID="computer-invite-dialog"
      dismissLabel={active() ? t("machines.hideInvite") : t("common.close")} dismissTestID="computer-invite-close"
      busy={issue.busy() || revoke.busy()} onOpenChange={(open) => visible.set(open)}
      actions={<>
        <If when={result()?.ok ? result()?.id : null}>
          {(id) => <Button variant="solid" label={t("machines.showComputer")} testID="computer-invite-show"
            onPress={() => { visible.set(false); openMachine(id()); }} />}
        </If>
        <If when={active() && !unavailable()}>
          <Button variant="dangerOutline" label={t("sharing.revoke")} onPress={() => void revoke()} busy={revoke.busy()} disabled={revoke.busy()} testID="computer-invite-revoke" />
        </If>
        <If when={!active() && !issue.busy() && (expired() || !!error() || result()?.ok === false)}>
          <Button label={t("sharing.createAgain")} variant="solid" onPress={() => void issue()} testID="computer-invite-again" />
        </If>
        <If when={needsSetup()}>
          <Button label={t("machines.openSharing")} onPress={sharing} testID="computer-open-sharing" />
          <If when={access()?.tailnetAccess != null}>
            <Button label={t("machines.enableTailnet")} variant="solid" onPress={() => void issue(true)} testID="computer-enable-tailnet" />
          </If>
        </If>
      </>}
    >
      <If when={needsSetup()}>
        <Txt tone="2" testID="computer-needs-sharing">{access()?.tailnetAccess != null ? t("machines.tailnetHint") : t("machines.needAddress")}</Txt>
      </If>
      <If when={!unavailable() ? active() : null}>
        {(invite) => <View class="gap-2" testID="computer-issued">
          <Txt>{t("machines.sendLink")}</Txt>
          <Txt size="small" tone="3">{t("machines.linkSafety", { duration: formatWholeSeconds(Math.max(1000, remaining())) })}</Txt>
          <If when={invite().endpoints[0]}>
            {(endpoint) => <EndpointShare endpoint={endpoint()} code={null} first={false} primary />}
          </If>
          <If when={invite().endpoints.length > 1}>
            <OtherEndpoints endpoints={invite().endpoints.slice(1)} code={null} />
          </If>
        </View>}
      </If>
      <If when={expired()} else={
        <If when={result()}>
          {(answer) => <Txt testID="computer-invite-result" tone={answer().ok ? "1" : "warning"}>
            {invitationResult(answer())}
          </Txt>}
        </If>
      }>
        <Txt testID="computer-invite-expired" tone="warning">{t("sharing.expired")}</Txt>
      </If>
      <StatusLine status={status()} multiline />
    </Dialog>
  );
}
