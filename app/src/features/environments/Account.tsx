import { cleanup, computed, openUrl, resource, signal, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge, formatDuration, joinDots, tn } from "../../i18n/format";
import { connectConfigured } from "../../shared/connectConfig";
import { reportAsync } from "../../shared/feedback";
import { failureText } from "../../shared/failures";
import { systemName } from "../../shared/names";
import { shareInFlight, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { windowFocused } from "../../lib/windowFocus";
import { openConnectBrowser, approveConnectHostRequest, listConnectHostRequests, rejectConnectHostRequest } from "../../store/connect";
import { isOnline } from "../../store/session";
import type { ActionResult, ConnectEnvironmentView, ConnectHostRequestView, ConnectListView, FailureCode } from "../../store/types";
import { Avatar } from "../../ui/Avatar";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Glyph } from "../../ui/Glyph";
import { IconButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { Menu, MenuItem, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { HeadEnd, RowEnd, SettingCard, SettingRow } from "../../ui/Setting";
import { valueFrame } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { errorStatus, StatusLine } from "../../ui/Status";
import { SkeletonRows } from "../../ui/Skeleton";
import { accountMachines, refreshAccountMachines, useAccountMachines } from "./accountMachines";
import { accountName, cancelSignIn, signedIn, signInAttempt, signOut } from "./accountState";
import { deregister } from "./actions";
import { TunnelUsage } from "./TunnelUsage";
import { CopyButton } from "../../shared/CopyButton";

const accountOpen = signal(false);
const awaitingMachine = signal(false);
const listRevision = signal(0);
const followUntil = signal(0);
const signInShown = signal(false);
const POLL_MS = 5_000;
const FOLLOW_MS = 120_000;
const LOOK_MS = 10_000;
const LOOKS = 30;

export const openAccount = () => accountOpen.set(true);
const following = () => accountOpen() || awaitingMachine();

const refreshList = () => {
  listRevision.update((value) => value + 1);
  refreshAccountMachines();
};

const followNewMachine = () => followUntil.set(Date.now() + FOLLOW_MS);

function pollAccount() {
  if (following() || Date.now() < followUntil()) refreshList();
  else followUntil.set(0);
}

function useAccountPolling() {
  const poll = pending();
  watch(() => signedIn() && (following() || followUntil() > 0), (active) => {
    if (active) poll.every(POLL_MS, () => untracked(pollAccount));
    else poll.cancel();
  });
}

export function ConnectButton(props: { list?: ConnectListView }) {
  const summary = () => {
    const list = props.list;
    if (!list) return undefined;
    if (list.error) return failureText(list.error);
    const full = list.tunnelLimit > 0 && list.tunnelsInUse >= list.tunnelLimit;
    return full ? t("connect.tunnels.usage", { used: list.tunnelsInUse, limit: list.tunnelLimit }) : tn("connect.machines", list.environments.length);
  };
  return (
    <If when={connectConfigured() && signedIn()}>
      <Menu label={t("connect.account")} align="end"
        trigger={<MenuTrigger variant="picker" label={accountName()} bare={isNarrow()} leading={<Avatar name={accountName()} size={16} />} testID="connect-account" />}>
        <MenuItem icon="cloud" label={t("connect.account")} description={summary()} onSelect={openAccount} testID="connect-account-open" />
        <MenuItem icon="refresh" label={t("connect.refresh")} onSelect={refreshList} testID="connect-card-refresh" />
        <MenuSeparator />
        <MenuItem icon="turn-off" label={t("connect.signOut")} onSelect={signOut} testID="connect-sign-out" />
      </Menu>
    </If>
  );
}

const signInBrowser = () => signInAttempt()?.kind === "browser";

function OpenSignInPage() {
  const pageUrl = () => (signInBrowser() ? signInAttempt()?.authorizeUrl : signInAttempt()?.verificationUrlComplete ?? signInAttempt()?.verificationUrl);
  return (
    <If when={pageUrl()}>
      {(url) => (
        <Button
          variant={signInBrowser() ? "outline" : "solid"}
          icon="external"
          label={signInBrowser() ? t("connect.openAgain") : t("connect.openSignIn")} labels={[t("connect.openAgain"), t("connect.openSignIn")]}
          onPress={() => void (signInBrowser() ? openConnectBrowser(url()) : openUrl(url()))}
          testID="connect-open"
        />
      )}
    </If>
  );
}

function SignInSteps() {
  return (
    <If when={!signInBrowser()} else={<Txt tone="2" testID="connect-browser-hint">{t("connect.browserHint")}</Txt>}>
      <View class="gap-2">
        <Txt tone="2">{t("connect.signInHint")}</Txt>
        <If when={signInAttempt()?.userCode}>
          {(code) => (
            <View class={valueFrame}>
              <Txt testID="connect-code" size="title" weight="medium" grow>{code()}</Txt>
              <CopyButton label={t("connect.copyCode")} text={code} />
            </View>
          )}
        </If>
        <If when={signInAttempt()?.expiresAt}>
          {(expires) => <Txt size="small" tone="3">{t("connect.codeExpires", { duration: formatDuration(Math.max(0, expires() - Date.now())) })}</Txt>}
        </If>
      </View>
    </If>
  );
}

export function SignInProgress() {
  signInShown.set(true);
  cleanup(() => signInShown.set(false));
  return (
    <If when={signInAttempt()} else={<View class="h-7 flex-row items-center gap-2"><Glyph kind="spin" /><Txt tone="3">{t("connection.connecting")}</Txt></View>}>
      <View class="gap-3">
        <SignInSteps />
        <View class="flex-row"><OpenSignInPage /></View>
      </View>
    </If>
  );
}

export function SignInDialog() {
  return (
    <Dialog
      testID="connect-sign-in"
      open={signInAttempt() !== null && !signInShown()}
      sticky
      title={t("connect.signInTitle")}
      dismissLabel={t("common.cancel")}
      dismissTestID="connect-sign-in-cancel"
      onOpen={() => {}}
      onOpenChange={(open) => {
        if (!open) cancelSignIn();
      }}
      actions={<OpenSignInPage />}
    >
      <SignInSteps />
    </Dialog>
  );
}

function RegisteredRow(props: { env: ConnectEnvironmentView }) {
  const linked = () => {
    const at = Date.parse(props.env.linkedAt);
    return Number.isFinite(at) ? t("connect.linkedAt", { age: formatAge(at, Date.now(), "ago") }) : undefined;
  };
  return (
    <SettingRow
      testID={`connect-registered-${props.env.envId}`}
      title={props.env.currentHost ? t("connect.thisMachineNamed", { name: props.env.label }) : props.env.label}
      description={linked()}
    >
      <RowEnd><Button label={t("connect.deregister")} onPress={() => void deregister(props.env)} testID={`connect-deregister-${props.env.envId}`} /></RowEnd>
    </SettingRow>
  );
}

const SLOW_JOIN_MS = 60_000;

const hostRequests = signal<ConnectHostRequestView[]>([]);
const deciding = signal<string | null>(null);
const loadHostRequests = shareInFlight(() => "", listConnectHostRequests);

const slowToJoin = (request: ConnectHostRequestView) => Date.now() - Date.parse(request.decidedAt ?? "") > SLOW_JOIN_MS;
const failedToJoin = (request: ConnectHostRequestView) => request.status === "linked" && slowToJoin(request);

const forgetHostRequest = (requestId: string) =>
  hostRequests.update((all) => all.filter((item) => item.requestId !== requestId));

function receiveHostRequests(listed: ConnectHostRequestView[]) {
  hostRequests.update((before) => {
    const active = listed.filter((item) => item.status === "pending" || item.status === "approved");
    const joining = before.filter((item) => item.status !== "pending" && !active.some((next) => next.requestId === item.requestId) && !isOnline(item.environmentId));
    return [...active, ...joining.map((item) => ({ ...item, status: "linked" as const }))];
  });
}

function JoinProgress(props: { request: ConnectHostRequestView }) {
  const text = () => {
    if (failedToJoin(props.request)) return t("connect.hostRequest.failed");
    return slowToJoin(props.request) ? t("connect.hostRequest.slow") : t("connect.hostRequest.waiting");
  };
  return (
    <>
      <Glyph kind={failedToJoin(props.request) ? "destructive" : "spin"} />
      <Txt size="small" tone={failedToJoin(props.request) ? "destructive" : "3"} lines={isNarrow() ? undefined : 1} shrink testID={`connect-host-request-waiting-${props.request.requestId}`}>
        {text()}
      </Txt>
    </>
  );
}

function HostRequestRow(props: { request: ConnectHostRequestView; requests: HostRequests }) {
  const id = () => props.request.requestId;
  const pending = () => props.request.status === "pending";
  const stop = () => {
    if (props.request.status === "linked") forgetHostRequest(id());
    else props.requests.reject(props.request);
  };
  const stopLabel = () => {
    if (pending()) return t("connect.hostRequest.reject");
    return failedToJoin(props.request) ? t("common.close") : t("common.cancel");
  };
  const about = () => joinDots([
    systemName(props.request.platform),
    [props.request.city, props.request.country].filter(Boolean).join(", "),
  ].filter(Boolean));
  return (
    <SettingRow
      testID={`connect-host-request-${id()}`}
      title={pending() ? t("connect.hostRequest.wants", { name: props.request.hostName }) : props.request.hostName}
      description={about()}
      detail={
        <If when={props.request.code} else={<StatusLine status={errorStatus(t("connect.hostRequest.keyMismatch"))} multiline />}>
          {(code) => (
            <View class="min-h-5 flex-row items-center gap-x-2" classList={{ "flex-wrap": pending() && isNarrow() }}>
              <If when={pending()} else={<JoinProgress request={props.request} />}>
                <Txt size="code" tone="1" testID={`connect-host-request-code-${id()}`}>{code()}</Txt>
                <Txt size="small" tone="3" lines={isNarrow() ? undefined : 1} shrink>{t("connect.hostRequest.checkCode")}</Txt>
              </If>
            </View>
          )}
        </If>
      }
    >
      <Button label={stopLabel()} labels={[t("connect.hostRequest.reject"), t("common.close"), t("common.cancel")]} variant={pending() ? "ghost" : "outline"}
        busy={deciding() === `reject:${id()}`} disabled={deciding() !== null} onPress={stop} testID={`connect-host-request-reject-${id()}`} />
      <If when={pending() && props.request.code}>
        <Button variant="solid" label={t("connect.device.approve")}
          busy={deciding() === `approve:${id()}`} disabled={deciding() !== null} onPress={() => props.requests.approve(props.request)} testID={`connect-host-request-add-${id()}`} />
      </If>
    </SettingRow>
  );
}

export function awaitMachine() {
  awaitingMachine.set(true);
  cleanup(() => awaitingMachine.set(false));
}

export type HostRequests = {
  approve: (request: ConnectHostRequestView) => void;
  reject: (request: ConnectHostRequestView) => void;
  error: () => FailureCode | null | undefined;
  visible: () => ConnectHostRequestView[];
  covers: (envId: string) => boolean;
};

function decide(requestId: string, approving: boolean, decision: Promise<ActionResult>) {
  deciding.set(`${approving ? "approve" : "reject"}:${requestId}`);
  reportAsync(decision.then((result) => {
    if (result.ok && approving) {
      const approved = { status: "approved" as const, decidedAt: new Date().toISOString() };
      hostRequests.update((all) => all.map((item) => item.requestId === requestId ? { ...item, ...approved } : item));
      followNewMachine();
    } else if (result.ok) forgetHostRequest(requestId);
    return result;
  })).finally(() => {
    deciding.set(null);
    refreshList();
  });
}

export function useHostRequests(shown: () => boolean = following): HostRequests {
  const loaded = resource(() => (shown() && signedIn() ? listRevision() : null), (revision) =>
    revision === null ? Promise.resolve(null) : loadHostRequests());
  watch(loaded, (view) => { if (view && !view.error) receiveHostRequests(view.requests); });
  watch(signedIn, (inside) => { if (!inside) hostRequests.set([]); });
  const visible = () => hostRequests().filter((request) => request.status === "pending" || !isOnline(request.environmentId));
  return {
    approve: (request) => decide(request.requestId, true, approveConnectHostRequest(request)),
    reject: (request) => decide(request.requestId, false, rejectConnectHostRequest(request)),
    error: () => loaded()?.error,
    visible,
    covers: (envId) => visible().some((request) => request.environmentId === envId),
  };
}

export function useMachinesRequests(joined: (envId: string) => void) {
  const look = pending();
  let away = false;
  watch(windowFocused, (focused) => {
    look.cancel();
    if (focused && away) refreshList();
    away = !focused;
    if (!focused) return;
    let looks = LOOKS;
    look.every(LOOK_MS, () => {
      looks -= 1;
      if (looks < 0) look.cancel();
      else listRevision.update((value) => value + 1);
    });
  });
  const requests = useHostRequests(() => true);
  let expected: string[] = [];
  watch(requests.visible, (shown) => {
    const arrived = expected.filter(isOnline);
    expected = shown.filter((request) => request.status !== "pending").map((request) => request.environmentId);
    arrived.forEach(joined);
  });
  return requests;
}

export function HostRequestRows(props: { requests: HostRequests }) {
  return (
    <Each of={props.requests.visible()} key={(request) => request.requestId}>
      {(request) => <HostRequestRow request={request()} requests={props.requests} />}
    </Each>
  );
}

export function AccountDialog() {
  const visible = computed(() => accountOpen() && signedIn());
  useAccountMachines(following);
  const requests = useHostRequests();
  useAccountPolling();
  return (
    <Dialog
      testID="connect-account-dialog"
      open={visible()}
      title={accountName()}
      dismissLabel={t("common.close")}
      onOpen={() => {}}
      onOpenChange={accountOpen.set}
    >
      <View class="gap-2">
        <TunnelUsage used={accountMachines()?.tunnelsInUse ?? 0} limit={accountMachines()?.tunnelLimit ?? 0}>
          <HeadEnd><IconButton icon="refresh" label={t("connect.refresh")} onPress={refreshList} testID="connect-account-refresh" /></HeadEnd>
        </TunnelUsage>
        <If when={requests.visible().length > 0}><SettingCard><HostRequestRows requests={requests} /></SettingCard></If>
        <SettingCard>
          <If when={accountMachines()} else={<SkeletonRows look="setting" count={2} label={t("sharing.loading")} testID="connect-account-loading" />}>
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
