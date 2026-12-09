import { openUrl, resource, signal, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge, formatDuration, tn } from "../../i18n/format";
import { askConfirm } from "../../shared/confirm";
import { connectConfigured } from "../../shared/connectConfig";
import { reportAsync } from "../../shared/feedback";
import { failureText } from "../../shared/failures";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { approveConnectHostRequest, listConnectEnvironments, listConnectHostRequests, rejectConnectHostRequest, unlinkDiscoveredEnvironment } from "../../store/connect";
import type { ActionResult, ConnectEnvironmentView, ConnectHostRequestView, ConnectListView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { SettingCard, SettingRow } from "../../ui/Setting";
import { Txt } from "../../ui/Txt";
import { account, accountName, cancelSignIn, signedIn, signIn, signInAttempt, signInError, signOut } from "./accountState";
import { refreshCloudEnvironments } from "./CloudRows";
import { TunnelUsage } from "./TunnelUsage";
import { CopyButton } from "../../shared/CopyButton";

const accountOpen = signal(false);
const listRevision = signal(0);
const followUntil = signal(0);
const POLL_MS = 10_000;
const FOLLOW_MS = 120_000;

export const openAccount = () => accountOpen.set(true);

const refreshList = () => {
  listRevision.update((value) => value + 1);
  refreshCloudEnvironments();
};

const followNewMachine = () => followUntil.set(Date.now() + FOLLOW_MS);

function pollAccount() {
  if (accountOpen()) refreshList();
  else if (Date.now() < followUntil()) void listConnectEnvironments().then(refreshCloudEnvironments).catch(() => {});
  else followUntil.set(0);
}

function useAccountPolling() {
  const poll = pending();
  watch(() => signedIn() && (accountOpen() || followUntil() > 0), (active) => {
    if (active) poll.every(POLL_MS, () => untracked(pollAccount));
    else poll.cancel();
  });
}

function Avatar() {
  const initial = () => accountName().trim().charAt(0).toUpperCase() || "S";
  return (
    <View class="size-7 shrink-0 items-center justify-center rounded-full bg-surface-3">
      <Txt weight="medium" tone="2">{initial()}</Txt>
    </View>
  );
}

export function ConnectCard(props: { list?: ConnectListView }) {
  const summary = () => {
    const list = props.list;
    const named = account()?.identity ? t("connect.title") : null;
    if (list?.error) return failureText(list.error);
    if (!list) return named ?? undefined;
    return [
      named,
      tn("connect.machines", list.environments.length),
      list.tunnelLimit > 0 ? t("connect.tunnels.usage", { used: list.tunnelsInUse, limit: list.tunnelLimit }) : null,
    ].filter((part) => part !== null).join(" · ");
  };
  return (
    <If when={connectConfigured()}>
      <View class="pt-5" testID="connect-card">
        <SettingCard>
          <If
            when={signedIn()}
            else={
              <SettingRow
                title={t("connect.title")}
                description={signInError() ?? t("connect.pitch")}
                leading={<View class="size-7 shrink-0 items-center justify-center rounded-full bg-surface-3"><Icon name="cloud" size={16} tone="2" /></View>}
              >
                <Button variant="solid" label={t("connect.signIn")} busy={signIn.busy()} disabled={signIn.busy()} onPress={() => void signIn()} testID="connect-account-sign-in" />
              </SettingRow>
            }
          >
            <SettingRow title={accountName()} description={summary()} leading={<Avatar />} testID="connect-account">
              <Button variant="outline" label={t("connect.accountPage")} onPress={openAccount} testID="connect-account-open" />
              <Menu label={t("connect.account")} align="end" width="narrow" testID="connect-account-menu"
                trigger={<MenuIconTrigger icon="more" size={26} iconSize={16} label={t("connect.account")} testID="connect-account-trigger" />}>
                <MenuItem icon="refresh" label={t("connect.refresh")} onSelect={refreshCloudEnvironments} testID="connect-card-refresh" />
                <MenuSeparator />
                <MenuItem label={t("connect.signOut")} onSelect={signOut} testID="connect-sign-out" />
              </Menu>
            </SettingRow>
          </If>
        </SettingCard>
      </View>
    </If>
  );
}

export function SignInDialog() {
  const attempt = () => signInAttempt();
  const browser = () => attempt()?.kind === "browser";
  const pageUrl = () => (browser() ? attempt()?.authorizeUrl : attempt()?.verificationUrlComplete ?? attempt()?.verificationUrl);
  return (
    <Dialog
      testID="connect-sign-in"
      open={attempt() !== null}
      title={t("connect.signInTitle")}
      dismissLabel={t("common.cancel")}
      dismissTestID="connect-sign-in-cancel"
      onOpen={() => {}}
      onOpenChange={(open) => {
        if (!open) cancelSignIn();
      }}
      actions={
        <>
          <If when={pageUrl()}>
            {(url) => (
              <Button
                variant={browser() ? "outline" : "solid"}
                icon="external"
                label={browser() ? t("connect.openAgain") : t("connect.openSignIn")}
                onPress={() => void openUrl(url())}
                testID="connect-open"
              />
            )}
          </If>
        </>
      }
    >
      <If when={!browser()} else={<Txt size="small" tone="3" testID="connect-browser-hint">{t("connect.browserHint")}</Txt>}>
        <View class="gap-2">
          <Txt size="small" tone="3">{t("connect.signInHint")}</Txt>
          <If when={attempt()?.userCode}>
            {(code) => (
              <View class="flex-row items-center gap-2 rounded-(--radius-row) bg-surface-1 px-2.5 py-2">
                <Txt testID="connect-code" size="title" weight="medium" grow>{code()}</Txt>
                <CopyButton label={t("connect.copyCode")} text={code} />
              </View>
            )}
          </If>
          <If when={attempt()?.expiresAt}>
            {(expires) => <Txt size="small" tone="3">{t("connect.codeExpires", { duration: formatDuration(Math.max(0, expires() - Date.now())) })}</Txt>}
          </If>
        </View>
      </If>
    </Dialog>
  );
}

function RegisteredRow(props: { env: ConnectEnvironmentView }) {
  const deregister = async () => {
    const accepted = await askConfirm({
      title: t("connect.deregisterTitle"),
      target: { icon: "cloud", name: props.env.label },
      body: t("connect.deregisterBody"),
      action: t("connect.deregister"),
      destructive: true,
    });
    if (accepted) reportAsync(unlinkDiscoveredEnvironment(props.env.envId).then((result) => {
      refreshList();
      return result;
    }));
  };
  const linked = () => {
    const at = Date.parse(props.env.linkedAt);
    const parts = [
      Number.isFinite(at) ? t("connect.linkedAt", { age: formatAge(at, Date.now()) }) : null,
      props.env.managedTunnel ? t("connect.tunnels.managed") : null,
    ].filter((part) => part !== null);
    return parts.length > 0 ? parts.join(" · ") : undefined;
  };
  return (
    <SettingRow
      testID={`connect-registered-${props.env.envId}`}
      title={props.env.currentHost ? t("connect.thisMachineNamed", { name: props.env.label }) : props.env.label}
      description={linked()}
    >
      <Button label={t("connect.deregister")} onPress={() => void deregister()} testID={`connect-deregister-${props.env.envId}`} />
    </SettingRow>
  );
}

function HostRequestRow(props: { request: ConnectHostRequestView; busy: boolean; decide: (decision: Promise<ActionResult>, approving: boolean) => void }) {
  const observed = () => [[props.request.city, props.request.country].filter(Boolean).join(", "), props.request.asOrganization]
    .filter(Boolean).join(" · ");
  const requested = () => {
    const at = Date.parse(props.request.createdAt);
    return Number.isFinite(at) ? formatAge(at, Date.now()) : props.request.createdAt;
  };
  return (
    <SettingRow
      testID={`connect-host-request-${props.request.requestId}`}
      title={props.request.hostName}
      top
      detail={
        <View class="gap-0.5">
          <Txt size="small" tone="3">{t("connect.hostRequest.reported", { platform: props.request.platform, arch: props.request.arch, version: props.request.version })}</Txt>
          <If when={observed()}>{(where) => <Txt size="small" tone="3">{t("connect.hostRequest.seenFrom", { place: where() })}</Txt>}</If>
          <Txt size="small" tone="3">{t("connect.hostRequest.requested", { age: requested() })}</Txt>
          <If when={props.request.code} else={<Txt size="small" tone="destructive">{t("connect.hostRequest.keyMismatch")}</Txt>}>
            {(code) => (
              <>
                <Txt size="code" tone="1" testID={`connect-host-request-code-${props.request.requestId}`}>{code()}</Txt>
                <Txt size="small" tone="3">{props.request.status === "pending" ? t("connect.hostRequest.checkCode") : t("connect.hostRequest.waiting")}</Txt>
              </>
            )}
          </If>
        </View>
      }
    >
      <Button label={t("connect.hostRequest.reject")} disabled={props.busy} onPress={() => props.decide(rejectConnectHostRequest(props.request), false)} testID={`connect-host-request-reject-${props.request.requestId}`} />
      <If when={props.request.status === "pending" && props.request.code}>
        <Button variant="solid" label={t("connect.hostRequest.add")} disabled={props.busy} onPress={() => props.decide(approveConnectHostRequest(props.request), true)} testID={`connect-host-request-add-${props.request.requestId}`} />
      </If>
    </SettingRow>
  );
}

function HostRequests() {
  const requests = resource(() => (accountOpen() && signedIn() ? listRevision() : null), (revision) =>
    revision === null ? Promise.resolve(null) : listConnectHostRequests());
  const busy = signal(false);
  const loaded = () => requests() ?? undefined;
  const visible = () => (loaded()?.requests ?? []).filter((request) => request.status === "pending" || request.status === "approved");
  const decide = (decision: Promise<ActionResult>, approving: boolean) => {
    busy.set(true);
    reportAsync(decision.then((result) => {
      if (approving && result.ok) followNewMachine();
      refreshList();
      return result;
    })).finally(() => busy.set(false));
  };
  return (
    <If when={visible().length > 0 || loaded()?.error}>
      <View class="gap-1" testID="connect-host-requests">
        <Txt size="small" tone="3">{t("connect.hostRequest.title")}</Txt>
        <SettingCard>
          <If when={!loaded()?.error} else={<SettingRow title={failureText(loaded()?.error)} />}>
            <Each of={visible()} key={(request) => request.requestId}>
              {(request) => <HostRequestRow request={request()} busy={busy()} decide={decide} />}
            </Each>
          </If>
        </SettingCard>
      </View>
    </If>
  );
}

export function AccountDialog() {
  const list = resource(() => (accountOpen() && signedIn() ? listRevision() : null), (revision) =>
    revision === null ? Promise.resolve(null) : listConnectEnvironments());
  const loaded = () => list() ?? undefined;
  useAccountPolling();
  return (
    <Dialog
      testID="connect-account-dialog"
      open={accountOpen() && signedIn()}
      title={accountName()}
      dismissLabel={t("common.close")}
      onOpen={() => {}}
      onOpenChange={accountOpen.set}
    >
      <View class="gap-2">
        <View class="flex-row items-center gap-2">
          <Txt size="small" tone="3" grow>{t("connect.accountHint")}</Txt>
          <IconButton icon="refresh" size={26} iconSize={14} label={t("connect.refresh")} onPress={refreshList} testID="connect-account-refresh" />
        </View>
        <If when={account()?.relay}>
          {(relay) => <Txt size="small" tone="4">{t("connect.signedInVia", { relay: relay() })}</Txt>}
        </If>
        <If when={loaded() && !loaded()?.error ? loaded() : undefined}>
          {(view) => <TunnelUsage used={view().tunnelsInUse} limit={view().tunnelLimit} />}
        </If>
        <HostRequests />
        <SettingCard>
          <If when={loaded()} else={<SettingRow title={t("sharing.loading")} />}>
            {(view) => (
              <If when={!view().error} else={<SettingRow title={failureText(view().error)} />}>
                <If when={view().environments.length > 0} else={<SettingRow title={t("connect.none")} description={t("connect.noneHint")} />}>
                  <Each of={view().environments} key={(env) => env.envId}>
                    {(env) => <RegisteredRow env={env()} />}
                  </Each>
                </If>
              </If>
            )}
          </If>
        </SettingCard>
      </View>
    </Dialog>
  );
}
