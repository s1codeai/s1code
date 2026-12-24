import { computed, resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge, formatClock, formatWholeSeconds, joinDots } from "../../i18n/format";
import { confirmAndRun } from "../../shared/confirm";
import { reportAsync } from "../../shared/feedback";
import { failureText } from "../../shared/failures";
import { networkNames } from "../../shared/connection";
import { CopyIconButton } from "../../shared/CopyButton";
import { machineName } from "../../shared/names";
import {
  hostAccess,
  revokeAuthorizedClient,
  revokeOtherClients,
  revokePairingLink,
  setNetworkAccess,
  setTailnetAccess,
  setTailscaleServe,
} from "../../store/environments";
import { hasPermission, isOnline, LOCAL, localOnline } from "../../store/session";
import type {
  ActionResult,
  AuthorizedClientView,
  ConnectApprovalState,
  ConnectDeviceView,
  ConnectHostView,
  ConnectTunnelState,
  EnvironmentView,
  NetworkAccessView,
  HostAccessView,
  PairingChoices,
  PairingLinkView,
} from "../../store/types";
import {
  approveConnectDevice,
  changingConnectDevice,
  connectHosts,
  denyConnectDevice,
  linkConnectHost,
  retryConnectHost,
  revokeConnectDevice,
  setConnectApproval,
  unlinkConnectHost,
  withDeviceApproval,
} from "../../store/connect";
import { task, watch } from "../../lib/reactive";
import { groupBy } from "../../lib/collections";
import { Button } from "../../ui/Button";
import { isNarrow } from "../../ui/layout";
import { Checkbox } from "../../ui/Checkbox";
import { Dialog } from "../../ui/Dialog";
import { Glyph } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { disclosure, Reveal } from "../../ui/motion";
import { SettingDisclosure } from "../settings/SettingDisclosure";
import { targetRow } from "../settings/navigation";
import { prefs } from "../settings/prefs";
import { GrantedScopes } from "./PairingPermissions";
import { SkeletonBar } from "../../ui/Skeleton";
import { RowEnd, SettingBlock, SettingGroup, SettingRow } from "../../ui/Setting";
import { Switch } from "../../ui/Switch";
import { Txt } from "../../ui/Txt";
import { busyStatus, StatusLine, warningStatus } from "../../ui/Status";
import { Row, settingText, Target } from "../settings/rows";
import { CreateLinkDialog, endpointStates, linkClock } from "./PairingInvite";
import { accessNames } from "./Permissions";
import type { PeerLists } from "./map/peerLines";
import { accessHint, accessLabels, LinkedMachines, peerRow } from "./LinkedMachines";
import { localEnvironmentAvailable } from "./LocalEnvironment";
import { openAccount } from "./Account";
import { signedIn, signIn, signInError } from "./accountState";
import { refreshCloudEnvironments } from "./CloudRows";
import { type LinkFailure, linkFailureStatus, TunnelLimitNotice } from "./TunnelUsage";

const rows = {
  network: settingText("sharing.network", { envId: LOCAL, aliases: ["sharing.networkOptions"], keywords: ["lan", "local network", "address", "bind"] }),
  tailscale: settingText("sharing.tailscale", { envId: LOCAL, keywords: ["tailscale", "https", "serve"] }),
  tailnet: settingText("machines.tailnetOnly", { envId: LOCAL, keywords: ["tailscale", "private"] }),
  create: settingText("sharing.invite", { aliases: ["sharing.create", "sharing.links"], keywords: ["pair", "qr", "invite", "code"] }),
  clients: settingText("sharing.clients", { aliases: ["connect.devices", "sharing.revokeOthers", "machines.access"], keywords: ["device", "revoke", "session", "approve"] }),
  revokeOthers: settingText("sharing.revokeOthers"),
  connect: settingText("machines.myDevices", { aliases: ["connect.title", "connect.requireApproval"], keywords: ["relay", "tunnel", "cloudflare"] }),
  approval: settingText("connect.requireApproval"),
};

export function accessRows(envId: string) {
  const canManage = envId !== LOCAL || localEnvironmentAvailable();
  return [
    ...(localOnline() ? [rows.network] : []),
    ...(localOnline() && localEnvironmentAvailable() ? [rows.tailscale, rows.tailnet] : []),
    ...(hasPermission(envId, "relayRead") ? [rows.connect] : []),
    ...(isOnline(envId) ? [rows.clients] : []),
    ...(canManage && hasPermission(envId, "accessWrite") ? [rows.create] : []),
    ...(canManage && hasPermission(envId, "accessRead") ? [peerRow] : []),
  ];
}

const revision = signal(0);
export { revision as accessRevision, refresh as refreshAccess };

const refresh = () => revision.update((value) => value + 1);

function refreshed(pending: Promise<ActionResult>): Promise<ActionResult> {
  return pending.then((result) => {
    refresh();
    return result;
  });
}

function LinkRow(props: { envId: string; manage: boolean; link: PairingLinkView; now: number }) {
  const revoke = task(() => reportAsync(refreshed(revokePairingLink(props.envId, props.link.id))));
  return (
    <Row
      entry={settingText("sharing.links", { scope: props.link.id, label: props.link.label ?? t("sharing.link") })}
      title={props.link.label ?? t("sharing.link")}
      description={[
        t("sharing.linkMeta", { expires: formatWholeSeconds(Math.max(1000, props.link.expiresAt - props.now)) }),
        accessNames[props.link.access](),
      ].join(" · ")}
      leading={<Glyph kind="ring" />}
      testID={`sharing-link-${props.link.id}`}
    >
      <If when={props.manage}>
        <RowEnd><Button size="small" variant="dangerOutline" label={t("sharing.revoke")} busy={revoke.busy()} disabled={revoke.busy()}
          onPress={() => void revoke()} testID={`sharing-link-revoke-${props.link.id}`} /></RowEnd>
      </If>
    </Row>
  );
}

function ClientRow(props: { envId: string; manage: boolean; client: AuthorizedClientView; sameName?: boolean }) {
  const when = (at: number, date: "always" | "auto" = "always") => formatClock(at, prefs().timeFormat === "12h" ? "12h" : "24h", Date.now(), date);
  const since = () => t("sharing.deviceSince", { when: when(props.client.pairedAt) });
  const label = () => props.sameName ? joinDots([props.client.name, since()]) : props.client.name;
  const revoke = async () => {
    const { envId, client } = props;
    const count = client.revocableSessions;
    const several = count != null && count > 1;
    const single = count === 1;
    const title = single ? t("sharing.endSessionTitle") : t("sharing.revokeTitle");
    const body = () => {
      if (client.agentLink) return t("sharing.revokeAgentBody");
      if (single) return t("sharing.revokeBody");
      const scope = several ? t("sharing.sessionsOnDevice", { count }) : t("sharing.legacyDevice");
      return [scope, t("sharing.connectAgain")].join(" ");
    };
    await confirmAndRun({
      title: client.agentLink ? t("sharing.revokeAgentTitle") : title,
      target: { icon: "cloud", name: label() },
      body: body(),
      action: single || client.agentLink ? t("sharing.revoke") : t("sharing.revokeDevice"),
      secondary: several ? t("sharing.onlyThisSession") : undefined,
      destructive: true,
    }, (choice) => refreshed(revokeAuthorizedClient(envId, client.id, single || choice === "secondary" ? "session" : "device")));
  };
  const details = disclosure();
  const live = () => props.client.revokedAt == null && (props.client.current || props.client.connected);
  const seen = () => live() ? t("sharing.connected") : t("sharing.lastSeen", { when: when(props.client.lastSeenAt, "auto") });
  const access = () => {
    if (!props.client.agentLink) return accessNames[props.client.access]();
    const level = props.client.peerAccess;
    return level ? accessLabels[level]() : t("sharing.unknownMode");
  };
  return (
    <Row
      entry={settingText("sharing.clients", { scope: props.client.id, label: props.client.name })}
      title={props.client.current ? t("sharing.thisDevice", { name: props.client.name }) : props.client.name}
      description={joinDots([props.client.agentLink ? t("map.grant") : "", access(), seen(), props.sameName ? since() : ""].filter(Boolean))}
      leading={<If when={props.client.agentLink} else={<Glyph kind={live() ? "success" : "idle"} />}>
        <Icon name="agent" size={14} tone="3" />
      </If>}
      testID={`sharing-client-${props.client.id}`}
      body={<Reveal open={details.open()} content={
        <View class="gap-2">
          <View class="gap-0.5">
            <If when={!props.sameName}><Txt size="small" tone="3" tabular>{since()}</Txt></If>
            <If when={props.client.revokedAt}>
              {(at) => <Txt size="small" tone="3" tabular>{t("sharing.revokedAt", { when: when(at()) })}</Txt>}
            </If>
            <If when={props.client.expiresAt && props.client.revokedAt == null ? props.client.expiresAt : undefined}>
              {(expires) => <Txt size="small" tone="3" tabular>{t("peer.expires", { date: when(expires()) })}</Txt>}
            </If>
          </View>
          <If when={props.client.peerAccess}>
            {(mode) => <Txt size="small" tone="2">{accessHint[mode()]()}</Txt>}
          </If>
          <GrantedScopes scopes={props.client.scopes} testID={`sharing-client-scopes-${props.client.id}`} />
        </View>
      } />}
    >
      <IconButton icon="chevron-right" label={t("sharing.deviceInfo", { name: label() })}
        testID={`sharing-client-details-${props.client.id}`} turned={details.open()} onPress={details.toggle} />
      <If when={props.client.revokedAt == null} else={<Txt size="small" tone="3">{t("sharing.revoked")}</Txt>}>
        <If when={props.manage && !props.client.current}>
          <RowEnd><Button size="small" variant="dangerOutline" label={t("sharing.revoke")}
            accessibilityLabel={t("sharing.revokeNamed", { name: label() })} onPress={() => void revoke()} testID={`sharing-client-revoke-${props.client.id}`} /></RowEnd>
        </If>
      </If>
    </Row>
  );
}

const connectDescriptions: Record<ConnectTunnelState, () => string> = {
  unlinked: () => t("connect.host.off"),
  starting: () => t("connect.tunnel.starting"),
  online: () => t("connect.host.reachable"),
  recovering: () => t("connect.host.unreachable"),
  unavailable: () => t("connect.host.unreachable"),
  unlinkPending: () => t("connect.tunnel.unlinkPending"),
};

function useConnectHost(envId: () => string) {
  const view = () => connectHosts()[envId()] ?? null;
  const failure = signal<LinkFailure | null>(null);
  const apply = (pending: Promise<ConnectHostView>) => {
    failure.set(null);
    return pending.then((next) => {
      if (next.error) {
        failure.set({ code: next.error });
        return false;
      }
      refreshCloudEnvironments();
      return true;
    }).catch(() => {
      failure.set({ code: null });
      return false;
    });
  };
  return { view, failure, apply };
}

type ConnectHostState = ReturnType<typeof useConnectHost>;

const isLinked = (view: ConnectHostView | null) => {
  const tunnel = view?.tunnel;
  return tunnel !== undefined && tunnel !== null && tunnel !== "unlinked";
};

const troubled = new Set<ConnectTunnelState | null | undefined>(["recovering", "unavailable"]);
const changing = new Set<ConnectTunnelState | null | undefined>(["starting", "unlinkPending"]);

function ConnectRows(props: { envId: string; host: ConnectHostState }) {
  const current = () => props.host.view();
  const relayChanged = () => current()?.relayChanged === true;
  const linked = () => isLinked(current()) && !relayChanged();
  const retryable = () => {
    const code = current()?.error;
    return code && code !== "localOwnerRequired" && code !== "insufficientScope" && code !== "unknownOp";
  };
  const approval = task((checked: boolean) => props.host.apply(setConnectApproval(props.envId, checked)));
  const switching = signal<boolean | null>(null);
  const toggle = task(async (on: boolean) => {
    switching.set(on);
    try {
      await props.host.apply(on ? linkConnectHost(props.envId) : unlinkConnectHost(props.envId));
    } finally {
      switching.set(null);
    }
  });
  const description = () => {
    const view = current();
    const target = switching();
    if (target !== null) return target ? t("connect.tunnel.linking") : t("connect.tunnel.unlinkPending");
    if (!view) return t("sharing.loading");
    if (view.error) return view.error === "localOwnerRequired" ? t("connect.hostHint") : failureText(view.error);
    if (relayChanged()) return t("connect.relayChanged");
    if (!signedIn() && !linked()) return signInError() ?? t("connect.host.signedOut");
    return connectDescriptions[view.tunnel ?? "unlinked"]();
  };
  const status = () => {
    const failed = linkFailureStatus(props.host.failure(), { testID: "sharing-connect-error" });
    if (failed) return failed;
    if (approval.busy()) return busyStatus(t("sharing.applying"));
    if (!current() || switching() !== null || changing.has(current()?.tunnel)) return busyStatus(description());
    return retryable() || relayChanged() || troubled.has(current()?.tunnel) ? warningStatus(description()) : null;
  };
  return (
    <>
      <Row
        entry={rows.connect}
        description={description()}
        status={status()}
        detail={<TunnelLimitNotice failure={props.host.failure()} onManage={openAccount} />}
        testID="sharing-connect-state"
      >
        <If when={retryable()}>
          <Button label={t("remote.retry")} variant="outline" testID="sharing-connect-retry" onPress={() => retryConnectHost(props.envId)} />
        </If>
        <If when={current() && !current()?.error ? current() : undefined}>
          {(view) => (
            <If when={signedIn() || linked()} else={
              <Button variant="outline" label={t("connect.signIn")} busy={signIn.busy()} disabled={signIn.busy()} onPress={() => void signIn()} testID="sharing-connect-sign-in" />
            }>
              <Switch
                testID="sharing-connect-switch"
                label={rows.connect.label()}
                checked={linked()}
                disabled={toggle.busy() || approval.busy() || !view().canLink || view().tunnel === "unlinkPending" || view().tunnel === "starting"}
                onChange={(on) => void toggle(on)}
              />
            </If>
          )}
        </If>
      </Row>
      <If when={linked()}>
        <Row entry={rows.approval} description={t("connect.requireApprovalHint")}>
          <Switch
            testID="sharing-connect-approval"
            label={rows.approval.label()}
            checked={current()?.requireApproval ?? false}
            disabled={!current()?.canChangePolicy || approval.busy() || toggle.busy()}
            onChange={(checked) => void approval(checked)}
          />
        </Row>
      </If>
    </>
  );
}

function NetworkRow(props: { envId: string; access: NetworkAccessView; machine: string }) {
  const change = async (enabled: boolean) => {
    await confirmAndRun({
      title: enabled ? t("sharing.networkOnTitle") : t("sharing.networkOffTitle"),
      target: { icon: "laptop", name: props.machine },
      body: enabled ? t("sharing.networkOnBody") : t("sharing.networkOffBody"),
      action: enabled ? t("sharing.networkOn") : t("sharing.networkOff"),
    }, () => refreshed(setNetworkAccess(props.envId, enabled)));
  };
  return (
    <Row
      entry={rows.network}
      description={props.access.locked ? t("sharing.networkLocked") : t("sharing.networkHint")}
      testID="sharing-network-row"
    >
      <Switch
        testID="sharing-network"
        label={rows.network.label()}
        checked={props.access.enabled}
        disabled={props.access.locked}
        onChange={(checked) => void change(checked)}
      />
    </Row>
  );
}

const approvalStates: Record<ConnectApprovalState, (device: ConnectDeviceView) => string> = {
  pending: () => t("connect.device.waiting"),
  approved: (device) => [t("connect.title"), t("connect.device.trusted", { age: formatAge(device.requestedAt, Date.now()) })].join(" · "),
  denied: () => t("connect.device.denied"),
};

function RevokeDeviceDialog(props: { request: { envId: string; device: ConnectDeviceView } | null; host: ConnectHostState; onClose: () => void }) {
  const requireApproval = signal(false);
  const canChange = () => props.host.view()?.canChangePolicy === true;
  const required = () => props.host.view()?.requireApproval === true;
  const choice = () => required() || (canChange() && requireApproval());
  const attempted = signal(false);
  watch(() => props.request, () => {
    attempted.set(false);
    requireApproval.set(canChange());
  });
  const revoke = task(async () => {
    const request = props.request;
    if (!request) return;
    attempted.set(true);
    const result = await props.host.apply(withDeviceApproval(request.envId, choice() && !required(), (envId) =>
      revokeConnectDevice(envId, request.device.key)));
    if (result && props.request === request) props.onClose();
  });
  return (
    <Dialog
      testID="connect-revoke-dialog"
      busy={revoke.busy()}
      status={attempted() ? <StatusLine status={linkFailureStatus(props.host.failure(), { testID: "connect-revoke-error" })} multiline /> : undefined}
      open={props.request !== null}
      title={t("connect.revokeTitle")}
      dismissLabel={t("common.cancel")}
      onOpenChange={(open) => {
        if (!open) props.onClose();
      }}
      actions={
        <Button variant="danger" label={t("sharing.revoke")} onPress={() => void revoke()} disabled={revoke.busy()} busy={revoke.busy()} testID="connect-revoke-confirm" />
      }
    >
      <View class="gap-3">
        <Txt weight="medium">{props.request?.device.label ?? t("connect.device.unnamed")}</Txt>
        <Txt size="small" tone="3">{required() ? t("connect.requireApprovalHint") : t("connect.revokeBody")}</Txt>
        <Checkbox testID="connect-revoke-approval" label={t("connect.requireApproval")} checked={choice()}
          disabled={revoke.busy() || !canChange() || required()} onChange={requireApproval.set}>
          <Txt size="small" shrink>{t("connect.requireApproval")}</Txt>
        </Checkbox>
      </View>
    </Dialog>
  );
}

function useConnectDevices(envId: () => string, host: ConnectHostState) {
  const revoking = signal<{ envId: string; device: ConnectDeviceView } | null>(null);
  const view = () => host.view();
  const manageable = () => isLinked(view()) && view()?.canManageDevices === true;
  const devices = () => (manageable() ? (view()?.devices ?? []).filter((device) => device.state !== "denied") : []);
  const revoke = (device: ConnectDeviceView) => {
    if (view()?.requireApproval) host.apply(revokeConnectDevice(envId(), device.key));
    else revoking.set({ envId: envId(), device });
  };
  return {
    revoking,
    revoke,
    pending: () => devices().filter((device) => device.state === "pending"),
    approved: () => devices().filter((device) => device.state !== "pending"),
  };
}

function ConnectDeviceRow(props: { envId: string; device: ConnectDeviceView; host: ConnectHostState; revoke: (device: ConnectDeviceView) => void }) {
  const name = () => props.device.label ?? t("connect.device.unnamed");
  const pending = () => props.device.state === "pending";
  const action = () => changingConnectDevice(props.envId, props.device.key);
  const busy = () => action() !== undefined;
  return (
    <Row
      entry={settingText("connect.devices", { scope: props.device.key, label: name() })}
      title={name()}
      description={approvalStates[props.device.state](props.device)}
      leading={<Glyph kind={pending() ? "warning" : "idle"} />}
      testID={`connect-device-${props.device.key}`}
    >
      <If when={props.device.verificationCode}>
        {(code) => <Txt size="code" tone={pending() ? "1" : "3"} testID={`connect-device-code-${props.device.key}`}>{code()}</Txt>}
      </If>
      <If when={pending()} else={
        <RowEnd><Button size="small" variant="dangerOutline" label={t("sharing.revoke")} disabled={busy()} busy={busy()} onPress={() => props.revoke(props.device)} testID={`connect-device-revoke-${props.device.key}`} /></RowEnd>
      }>
        <Button label={t("connect.device.deny")} disabled={busy()} busy={action() === "deny"} onPress={() => void props.host.apply(denyConnectDevice(props.envId, props.device.key))} testID={`connect-device-deny-${props.device.key}`} />
        <Button variant="solid" label={t("connect.device.approve")} disabled={busy()} busy={action() === "approve"} onPress={() => void props.host.apply(approveConnectDevice(props.envId, props.device.key))} testID={`connect-device-approve-${props.device.key}`} />
      </If>
    </Row>
  );
}

function NetworkOptions(props: { env: EnvironmentView; access: HostAccessView }) {
  const tailnetServed = () => props.access.endpoints.some((endpoint) => endpoint.network === "tailnet" && endpoint.origin.startsWith("https://"));
  const tailnet = task((enabled: boolean) => reportAsync(refreshed(setTailnetAccess(enabled))));
  const serve = task((enabled: boolean) => reportAsync(refreshed(setTailscaleServe(props.env.envId, enabled))));
  const targeted = () => [rows.network, rows.tailnet, rows.tailscale].some((row) => targetRow() === row.id);
  const summary = () => joinDots([
    props.access.networkAccess.active ? rows.network.label() : "",
    props.access.tailnetAccess ? rows.tailnet.label() : "",
    tailnetServed() ? rows.tailscale.label() : "",
  ].filter(Boolean)) || t("sharing.networkOptionsHint");
  const busy = () => serve.busy() || tailnet.busy();
  return (
    <SettingDisclosure title={t("sharing.networkOptions")} targeted={targeted()} detail={summary()} testID="sharing-network-options">
      <If when={props.env.envId === LOCAL}>
        <NetworkRow envId={props.env.envId} access={props.access.networkAccess} machine={machineName(props.env)} />
      </If>
      <If when={props.access.canConfigureServe}>
        <If when={props.env.envId === LOCAL && props.access.tailnetAccess != null}>
          <Row entry={rows.tailnet} description={t("machines.tailnetDescription")} status={tailnet.busy() ? busyStatus(t("sharing.applying")) : null}>
            <Switch testID="sharing-tailnet-direct" label={rows.tailnet.label()} checked={props.access.tailnetAccess === true}
              disabled={busy()} onChange={(checked) => void tailnet(checked)} />
          </Row>
        </If>
        <Row entry={rows.tailscale} description={t("sharing.tailscaleHint")} status={serve.busy() ? busyStatus(t("sharing.applying")) : null}>
          <Switch testID="sharing-tailscale" label={rows.tailscale.label()} checked={tailnetServed()}
            disabled={busy()} onChange={(checked) => void serve(checked)} />
        </Row>
      </If>
      <If when={props.access.endpoints.length > 0}>
        <SettingBlock>
          <View class="gap-1.5" testID="sharing-addresses">
            <Each of={props.access.endpoints} key={(endpoint) => endpoint.origin}>
              {(endpoint) => <View class="min-w-0 flex-row items-center gap-2">
                <View class="min-w-0 flex-1">
                  <Txt size="code">{endpoint().origin}</Txt>
                  <Txt size="small" tone={endpoint().state === "ready" ? "3" : "warning"}>
                    {joinDots([networkNames[endpoint().network](), endpointStates[endpoint().state]()])}
                  </Txt>
                </View>
                <CopyIconButton label={t("sharing.copyAddress")} text={() => endpoint().origin} />
              </View>}
            </Each>
            <Txt size="small" tone="3">{t("sharing.addressHint")}</Txt>
          </View>
        </SettingBlock>
      </If>
    </SettingDisclosure>
  );
}

export function MachineAccess(props: { env: EnvironmentView; directory: PeerLists }) {
  const envId = () => props.env.envId;
  const access = resource(() => hasPermission(envId(), "accessRead") && ({
    envId: envId(), revision: revision(), manage: props.env.permissions?.accessWrite,
  }), (request) => hostAccess(request.envId));
  const host = useConnectHost(envId);
  const relay = () => hasPermission(envId(), "relayRead");
  const canInvite = () => props.env.permissions?.level ? hasPermission(envId(), "accessWrite") : hasPermission(envId(), "accessRead");
  const connectDevices = useConnectDevices(envId, host);
  const creating = signal<{ envId: string; choices: PairingChoices } | null>(null);
  const invite = () => {
    const view = current();
    if (!access.loading() && view?.canManageDevices && canInvite()) creating.set({ envId: envId(), choices: view.pairing });
  };
  const current = () => hasPermission(envId(), "accessRead") ? access() : undefined;
  const network = () => envId() === LOCAL ? current()?.networkAccess : undefined;
  const active = () => (current()?.clients ?? []).filter((client) => client.revokedAt == null);
  const byName = computed(() => groupBy(active(), (client) => client.name));
  const revoked = () => (current()?.clients ?? []).filter((client) => client.revokedAt != null);
  const others = () => active().filter((client) => !client.current);
  const now = linkClock(() => (current()?.links ?? []).reduce((until, link) => Math.max(until, link.expiresAt), 0));
  const links = () => (current()?.links ?? []).filter((link) => link.expiresAt > now());
  const revokeOthers = () => {
    const machine = envId();
    return confirmAndRun({
      title: t("sharing.revokeOthersTitle"),
      target: { icon: "laptop", name: machineName(props.env) },
      body: t("sharing.revokeOthersBody"),
      action: t("sharing.revoke"),
      destructive: true,
    }, () => refreshed(revokeOtherClients(machine)));
  };
  const count = () => {
    const view = current();
    return view ? links().length + view.clients.length + connectDevices.pending().length + connectDevices.approved().length : 0;
  };
  const refused = () => current()?.error;
  const fromBrowser = () => envId() === LOCAL && !localEnvironmentAvailable() && refused() === "localOwnerRequired";
  return (
    <>
      <If when={relay() || network() || current()?.canConfigureServe}>
        <SettingGroup label={t("machines.access")} testID="sharing-machine">
          <If when={relay()}><ConnectRows envId={envId()} host={host} /></If>
          <If when={network() || current()?.canConfigureServe ? current() : undefined}>
            {(state) => <NetworkOptions env={props.env} access={state()} />}
          </If>
        </SettingGroup>
      </If>
      <If when={isOnline(envId())}>
        <Target entry={rows.clients}>
          <If when={hasPermission(envId(), "accessRead") && !refused()} else={
            <SettingGroup label={t("sharing.clients")}>
              <SettingRow title={fromBrowser() || !refused() ? t("machines.noAccess") : failureText(refused())}
                description={fromBrowser() ? t("sharing.manageOnHost") : t("sharing.noAccessHint")} testID="sharing-no-access" />
            </SettingGroup>
          }>
            <SettingGroup
              label={t("sharing.clients")}
              testID="sharing-clients"
              trailing={
                <If when={current()?.canManageDevices || (access.loading() && canInvite())}>
                  <If when={others().length > 0}>
                    <Target entry={rows.revokeOthers}>
                      <Button label={isNarrow() ? t("sharing.revokeShort") : rows.revokeOthers.label()} accessibilityLabel={rows.revokeOthers.label()}
                        onPress={() => void revokeOthers()} testID="sharing-revoke-others" />
                    </Target>
                  </If>
                  <Target entry={rows.create}>
                    <Button variant="outline" icon="plus" label={rows.create.label()} disabled={access.loading() || !current()?.canManageDevices} onPress={invite} testID="sharing-create" />
                  </Target>
                </If>
              }
            >
              <If when={access.loading() && !current()}><SettingBlock><SkeletonBar class="h-2 w-36" /></SettingBlock></If>
              <If when={current() && count() === 0}><SettingRow title={t("sharing.noClients")} description={t("sharing.noClientsHint")} testID="sharing-clients-empty" /></If>
              <If when={current() && count() > 0}>
                <Each of={connectDevices.pending()} key={(device) => device.key}>
                  {(device) => <ConnectDeviceRow envId={envId()} device={device()} host={host} revoke={connectDevices.revoke} />}
                </Each>
                <Each of={links()} key={(link) => link.id}>
                  {(link) => <LinkRow envId={envId()} manage={current()?.canManageDevices === true} link={link()} now={now()} />}
                </Each>
                <Each of={active()} key={(client) => client.id}>
                  {(client) => <ClientRow envId={envId()} manage={current()?.canManageDevices === true} client={client()}
                    sameName={(byName().get(client().name)?.length ?? 0) > 1} />}
                </Each>
                <Each of={connectDevices.approved()} key={(device) => device.key}>
                  {(device) => <ConnectDeviceRow envId={envId()} device={device()} host={host} revoke={connectDevices.revoke} />}
                </Each>
                <If when={revoked().length > 0}>
                  <SettingDisclosure title={t("sharing.pastAccess", { count: revoked().length })} testID="sharing-past">
                    <Each of={revoked()} key={(client) => client.id}>
                      {(client) => <ClientRow envId={envId()} manage={false} client={client()} />}
                    </Each>
                  </SettingDisclosure>
                </If>
              </If>
            </SettingGroup>
          </If>
        </Target>
        <RevokeDeviceDialog request={connectDevices.revoking()} host={host} onClose={() => connectDevices.revoking.set(null)} />
      </If>
      <LinkedMachines env={props.env} directory={props.directory} refresh={refresh} />
      <If when={creating()?.envId === envId() && canInvite() ? creating() : null}>
        {(target) => <CreateLinkDialog envId={target().envId} name={machineName(props.env)} choices={target().choices} refresh={refresh} onClose={() => creating.set(null)} />}
      </If>
    </>
  );
}
