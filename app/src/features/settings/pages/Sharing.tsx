import { Image, resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { Chevron } from "../../../ui/motion";
import { formatAge, formatDuration } from "../../../i18n/format";
import { confirmAndRun } from "../../../shared/confirm";
import { reportAsync } from "../../../shared/feedback";
import { failureText } from "../../../shared/failures";
import { environmentName } from "../../../shared/names";
import {
  createPairingLink,
  hostAccess,
  revokeAuthorizedClient,
  revokeOtherClients,
  revokePairingLink,
  setNetworkAccess,
  setTailscaleServe,
} from "../../../store/environments";
import { environmentOf, hasPermission, LOCAL } from "../../../store/session";
import { settingsTarget as targetEnv } from "../../environments/target";
import { SettingsScope } from "../SettingsScope";
import type {
  ActionResult,
  AuthorizedClientView,
  ConnectApprovalState,
  ConnectDeviceView,
  ConnectHostView,
  ConnectTunnelState,
  EndpointState,
  IssuedPairingLink,
  NetworkAccessView,
  PairingEndpointView,
  PairingLinkView,
} from "../../../store/types";
import {
  approveConnectDevice,
  connectHost,
  denyConnectDevice,
  linkConnectHost,
  revokeConnectDevice,
  setConnectApproval,
  unlinkConnectHost,
  waitConnectHost,
} from "../../../store/connect";
import { task, watch } from "../../../lib/reactive";
import { Button } from "../../../ui/Button";
import { Checkbox } from "../../../ui/Checkbox";
import { Dialog } from "../../../ui/Dialog";
import { Glyph, type GlyphKind } from "../../../ui/Glyph";
import { Segmented } from "../../../ui/Segmented";
import { SkeletonBar } from "../../../ui/Skeleton";
import { SettingBlock, SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { Switch } from "../../../ui/Switch";
import { TextField } from "../../../ui/TextField";
import { Pressable } from "../../../ui/Pressable";
import { Txt } from "../../../ui/Txt";
import { errorStatus, StatusLine } from "../../../ui/Status";
import { Row, settingText, Target } from "../rows";
import { accessNames, ConnectionPermissions } from "../../environments/Permissions";
import { openAccount } from "../../environments/Account";
import { signedIn, signIn, signInError } from "../../environments/accountState";
import { refreshCloudEnvironments } from "../../environments/CloudRows";
import { type LinkFailure, linkFailureStatus, TunnelLimitNotice } from "../../environments/TunnelUsage";
import { CopyButton } from "../../../shared/CopyButton";

const rows = {
  target: settingText("settings.target"),
  network: settingText("sharing.network", { keywords: ["lan", "local network", "address", "bind"] }),
  tailscale: settingText("sharing.tailscale", { keywords: ["tailscale", "https", "serve"] }),
  create: settingText("sharing.invite", { aliases: ["sharing.create", "sharing.links"], keywords: ["pair", "qr", "invite", "code"] }),
  clients: settingText("sharing.clients", { aliases: ["connect.devices"], keywords: ["device", "revoke", "session", "approve"] }),
  revokeOthers: settingText("sharing.revokeOthers"),
  connect: settingText("connect.title", { scope: "host", keywords: ["relay", "tunnel", "cloudflare"] }),
  approval: settingText("connect.requireApproval"),
};

export const sharingRows = () => Object.values(rows);

type Access = "standard" | "readOnly";

const endpointStates: Record<EndpointState, () => string> = {
  ready: () => t("sharing.endpoint.ready"),
  httpsPending: () => t("sharing.endpoint.httpsPending"),
  loopback: () => t("sharing.endpoint.loopback"),
};

const revision = signal(0);

const refresh = () => revision.update((value) => value + 1);

function refreshed(pending: Promise<ActionResult>): Promise<ActionResult> {
  return pending.then((result) => {
    refresh();
    return result;
  });
}

function after(pending: Promise<ActionResult>) {
  reportAsync(refreshed(pending));
}

function EndpointShare(props: { endpoint: PairingEndpointView; code: string | null | undefined; first: boolean }) {
  const showQr = signal(props.first);
  return (
    <View testID="sharing-issued-endpoint" class="gap-1.5 py-1">
      <View class="flex-row flex-wrap items-center gap-2">
        <View class="min-w-0 flex-1">
          <Txt size="code" tone="1" lines={1} shrink>{props.endpoint.origin}</Txt>
          <Txt size="small" tone={props.endpoint.state === "ready" ? "3" : "warning"}>{endpointStates[props.endpoint.state]()}</Txt>
        </View>
        <CopyButton label={t("sharing.copyLink")} text={() => props.endpoint.link} testID="sharing-copy-link" />
        <If when={props.code}>
          {(code) => <CopyButton label={t("sharing.copyCode")} text={code} testID="sharing-copy-code" />}
        </If>
        <If when={props.endpoint.qrSvg}>
          <Button label={showQr() ? t("sharing.hideQr") : t("sharing.showQr")} onPress={() => showQr.set(!showQr())} testID="sharing-show-qr" />
        </If>
      </View>
      <If when={showQr() ? props.endpoint.qrSvg : undefined}>
        {(svg) => (
          <View class="items-start">
            <Image
              testID="sharing-qr"
              src={`data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg())}`}
              accessibilityLabel={t("sharing.qrLabel")}
              class="size-[168px] rounded-(--radius-row) bg-white p-2"
            />
          </View>
        )}
      </If>
    </View>
  );
}

function OtherEndpoints(props: { endpoints: PairingEndpointView[]; code: string | null | undefined }) {
  const open = signal(false);
  return (
    <View class="gap-1">
      <Pressable shape="chip" label={t("sharing.otherAddresses")} expanded={open()} onPress={() => open.update((value) => !value)} testID="sharing-other-addresses">
        <View class="flex-row items-center gap-1">
          <Txt size="small" tone="3">{t("sharing.otherAddresses")}</Txt>
          <Chevron open={open()} size={12} tone="3" />
        </View>
      </Pressable>
      <If when={open()}>
        <Each of={props.endpoints} key={(endpoint) => endpoint.origin}>
          {(endpoint) => <EndpointShare endpoint={endpoint()} code={props.code} first={false} />}
        </Each>
      </If>
    </View>
  );
}

function CreateLinkDialog(props: { envId: string; onClose: () => void }) {
  const label = signal("");
  const access = signal<Access>("standard");
  const error = signal<string | null>(null);
  const link = signal<IssuedPairingLink | null>(null);
  const create = task(async () => {
    error.set(null);
    try {
      const issuedLink = await createPairingLink(props.envId, {
        label: label().trim() || null,
        readOnly: access() === "readOnly",
        scopes: null,
        ttlSeconds: null,
        tailscale: false,
      });
      if (issuedLink.error) error.set(failureText(issuedLink.error));
      else {
        link.set(issuedLink);
        refresh();
      }
    } catch {
      error.set(failureText(null));
    }
  });
  return (
    <Dialog
      testID="sharing-create-dialog"
      open
      title={t("sharing.createTitle")}
      dismissLabel={link() === null ? t("common.cancel") : t("common.close")}
      dismissTestID={link() === null ? "sharing-create-cancel" : "sharing-create-close"}
      onOpen={() => {}}
      onOpenChange={(open) => {
        if (!open) props.onClose();
      }}
      status={<StatusLine status={errorStatus(error(), { testID: "sharing-create-error" })} />}
      actions={
        <If when={link() === null}>
          <Button variant="solid" label={t("sharing.create")} busy={create.busy()} disabled={create.busy()} onPress={() => void create()} testID="sharing-create-link" />
        </If>
      }
    >
      <If when={link()} else={
        <View class="gap-3">
          <View class="gap-1">
            <Txt size="small" tone="3">{t("sharing.label")}</Txt>
            <TextField
              testID="sharing-label"
              label={t("sharing.label")}
              placeholder={t("sharing.labelPlaceholder")}
              value={label()}
              width="full"
              onEdit={(value) => label.set(value)}
            />
          </View>
          <View class="gap-1">
            <Txt size="small" tone="3">{t("sharing.access")}</Txt>
            <Segmented<Access>
              testID="sharing-access"
              label={t("sharing.access")}
              value={access()}
              options={[
                { value: "readOnly", label: t("sharing.access.readOnly"), testID: "sharing-access-readOnly" },
                { value: "standard", label: t("sharing.access.standard"), testID: "sharing-access-standard" },
              ]}
              onChange={(value) => access.set(value)}
            />
            <Txt size="small" tone="3">{access() === "readOnly" ? t("sharing.access.readOnlyHint") : t("sharing.access.standardHint")}</Txt>
          </View>
        </View>
      }>
        {(issuedLink) => (
          <View testID="sharing-issued" class="gap-1">
            <Txt size="small" tone="3">
              {issuedLink().expiresAt ? t("sharing.expiresIn", { duration: formatDuration(Math.max(0, (issuedLink().expiresAt ?? 0) - Date.now())) }) : t("sharing.issued")}
            </Txt>
            <If when={issuedLink().endpoints[0]}>
              {(endpoint) => <EndpointShare endpoint={endpoint()} code={issuedLink().code} first />}
            </If>
            <If when={issuedLink().endpoints.every((endpoint) => endpoint.state === "loopback")}>
              <Txt size="small" tone="warning" testID="sharing-only-local">{t("sharing.onlyThisMachine")}</Txt>
            </If>
            <If when={issuedLink().endpoints.length > 1}>
              <OtherEndpoints endpoints={issuedLink().endpoints.slice(1)} code={issuedLink().code} />
            </If>
            <If when={issuedLink().tailnetReason}>
              {(reason) => <Txt size="small" tone="warning">{reason()}</Txt>}
            </If>
          </View>
        )}
      </If>
    </Dialog>
  );
}

function LinkRow(props: { envId: string; manage: boolean; link: PairingLinkView }) {
  return (
    <Row
      entry={settingText("sharing.links", { scope: props.link.id, label: props.link.label ?? t("sharing.link") })}
      title={props.link.label ?? t("sharing.link")}
      description={[
        t("sharing.linkMeta", { expires: formatDuration(Math.max(0, props.link.expiresAt - Date.now())) }),
        accessNames[props.link.access](),
      ].join(" · ")}
      leading={<Glyph kind="ring" />}
      testID={`sharing-link-${props.link.id}`}
    >
      <If when={props.manage}>
        <Button label={t("sharing.revoke")} onPress={() => after(revokePairingLink(props.envId, props.link.id))} testID={`sharing-link-revoke-${props.link.id}`} />
      </If>
    </Row>
  );
}

function ClientRow(props: { envId: string; manage: boolean; client: AuthorizedClientView }) {
  const revoke = async () => {
    await confirmAndRun({
      title: t("sharing.revokeTitle"),
      target: { icon: "cloud", name: props.client.name },
      body: t("sharing.revokeBody"),
      action: t("sharing.revoke"),
      destructive: true,
    }, () => refreshed(revokeAuthorizedClient(props.envId, props.client.id)));
  };
  const seen = () => (props.client.connected ? t("sharing.connected") : t("sharing.lastSeen", { age: formatAge(props.client.lastSeenAt, Date.now()) }));
  return (
    <Row
      entry={settingText("sharing.clients", { scope: props.client.id, label: props.client.name })}
      title={props.client.current ? t("sharing.thisDevice", { name: props.client.name }) : props.client.name}
      description={[seen(), accessNames[props.client.access]()].join(" · ")}
      leading={<Glyph kind={props.client.connected ? "success" : "idle"} />}
      testID={`sharing-client-${props.client.id}`}
    >
      <If when={props.client.revokedAt == null} else={<Txt size="small" tone="3">{t("sharing.revoked")}</Txt>}>
        <If when={props.manage && !props.client.current}>
          <Button label={t("sharing.revoke")} onPress={() => void revoke()} testID={`sharing-client-revoke-${props.client.id}`} />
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
  const view = signal<ConnectHostView | null>(null);
  const failure = signal<LinkFailure | null>(null);
  watch(() => ({ envId: envId(), allowed: hasPermission(envId(), "relayRead") }), ({ envId: target, allowed }) => {
    const follow = { live: true };
    view.set(null);
    failure.set(null);
    if (!allowed) return;
    const run = async () => {
      let current = await connectHost(target);
      while (follow.live) {
        view.set(current);
        if (current.error || !current.revision) return;
        current = await waitConnectHost(target, current.revision);
      }
    };
    run().catch(() => {
      if (follow.live) failure.set({ code: null });
    });
    return () => {
      follow.live = false;
    };
  });
  const apply = (pending: Promise<ConnectHostView>) => {
    failure.set(null);
    return pending.then((next) => {
      if (next.error) failure.set({ code: next.error });
      else {
        view.set(next);
        refreshCloudEnvironments();
      }
    }).catch(() => failure.set({ code: null }));
  };
  return { view, failure, apply };
}

type ConnectHostState = ReturnType<typeof useConnectHost>;

const isLinked = (view: ConnectHostView | null) => {
  const tunnel = view?.tunnel;
  return tunnel !== undefined && tunnel !== null && tunnel !== "unlinked";
};

const tunnelGlyphs: Record<ConnectTunnelState, GlyphKind> = {
  unlinked: "ring",
  starting: "spin",
  online: "success",
  recovering: "warning",
  unavailable: "warning",
  unlinkPending: "spin",
};

function ConnectRows(props: { envId: string; host: ConnectHostState }) {
  const current = () => props.host.view();
  const relayChanged = () => current()?.relayChanged === true;
  const linked = () => isLinked(current()) && !relayChanged();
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
    if (view.error) return t("connect.hostHint");
    if (relayChanged()) return t("connect.relayChanged");
    if (!signedIn() && !linked()) return signInError() ?? t("connect.host.signedOut");
    return connectDescriptions[view.tunnel ?? "unlinked"]();
  };
  const glyph = (): GlyphKind => {
    if (switching() !== null) return "spin";
    return relayChanged() ? "warning" : tunnelGlyphs[current()?.tunnel ?? "unlinked"];
  };
  return (
    <>
      <Row
        entry={rows.connect}
        title={t("connect.title")}
        description={description()}
        status={linkFailureStatus(props.host.failure(), { testID: "sharing-connect-error" })}
        leading={<Glyph kind={glyph()} />}
        detail={<TunnelLimitNotice failure={props.host.failure()} onManage={openAccount} />}
        testID="sharing-connect-state"
      >
        <If when={current() && !current()?.error ? current() : undefined}>
          {(view) => (
            <If when={signedIn() || linked()} else={
              <Button variant="outline" label={t("connect.signIn")} busy={signIn.busy()} disabled={signIn.busy()} onPress={() => void signIn()} testID="sharing-connect-sign-in" />
            }>
              <Switch
                testID="sharing-connect-switch"
                label={t("connect.title")}
                checked={linked()}
                disabled={toggle.busy() || !view().canLink || view().tunnel === "unlinkPending" || view().tunnel === "starting"}
                onChange={(on) => void toggle(on)}
              />
            </If>
          )}
        </If>
      </Row>
      <If when={linked()}>
        <Row entry={rows.approval} description={t("connect.requireApprovalHint")} leading={<View class="size-3.5 shrink-0" />}>
          <Switch
            testID="sharing-connect-approval"
            label={rows.approval.label()}
            checked={current()?.requireApproval ?? false}
            disabled={!current()?.canChangePolicy}
            onChange={(checked) => props.host.apply(setConnectApproval(props.envId, checked))}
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
      leading={<Glyph kind={props.access.active ? "success" : "ring"} />}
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
  const requireApproval = signal(true);
  watch(() => props.request, () => requireApproval.set(true));
  const revoke = () => {
    const request = props.request;
    if (!request) return;
    const approve = requireApproval();
    props.host.apply(revokeConnectDevice(request.envId, request.device.key).then(async (view) =>
      view.error || !approve ? view : setConnectApproval(request.envId, true)));
    props.onClose();
  };
  return (
    <Dialog
      testID="connect-revoke-dialog"
      open={props.request !== null}
      title={t("connect.revokeTitle")}
      dismissLabel={t("common.cancel")}
      onOpenChange={(open) => {
        if (!open) props.onClose();
      }}
      actions={
        <Button variant="danger" label={t("sharing.revoke")} onPress={revoke} testID="connect-revoke-confirm" />
      }
    >
      <View class="gap-3">
        <Txt size="small" tone="3">{t("connect.revokeBody")}</Txt>
        <View class="flex-row items-center gap-2">
          <Checkbox testID="connect-revoke-approval" label={t("connect.requireApproval")} checked={requireApproval()} onChange={requireApproval.set} />
          <Txt size="small">{t("connect.requireApproval")}</Txt>
        </View>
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
        <Button label={t("sharing.revoke")} onPress={() => props.revoke(props.device)} testID={`connect-device-revoke-${props.device.key}`} />
      }>
        <Button label={t("connect.device.deny")} onPress={() => props.host.apply(denyConnectDevice(props.envId, props.device.key))} testID={`connect-device-deny-${props.device.key}`} />
        <Button variant="solid" label={t("connect.device.approve")} onPress={() => props.host.apply(approveConnectDevice(props.envId, props.device.key))} testID={`connect-device-approve-${props.device.key}`} />
      </If>
    </Row>
  );
}

export function SharingPage() {
  const target = () => environmentOf(targetEnv());
  const access = resource(() => hasPermission(targetEnv(), "accessRead") && ({
    envId: targetEnv(), revision: revision(), manage: target()?.permissions?.accessWrite,
  }), ({ envId }) => hostAccess(envId));
  const host = useConnectHost(targetEnv);
  const relay = () => hasPermission(targetEnv(), "relayRead");
  const canInvite = () => target()?.permissions?.level ? hasPermission(targetEnv(), "accessWrite") : hasPermission(targetEnv(), "accessRead");
  const connectDevices = useConnectDevices(targetEnv, host);
  const creating = signal<string | null>(null);
  const current = () => (access.loading() ? undefined : access());
  const tailnetServed = () => current()?.endpoints.some((endpoint) => endpoint.network === "tailnet") ?? false;
  const activeClients = () => (current()?.clients ?? []).filter((client) => client.revokedAt == null);
  const others = () => activeClients().filter((client) => !client.current);
  const machineName = () => {
    const env = environmentOf(targetEnv());
    return env ? environmentName(env) : t("sharing.thisMachine");
  };
  const count = () => {
    const view = current();
    return view ? view.links.length + view.clients.length + connectDevices.pending().length + connectDevices.approved().length : 0;
  };
  return (
    <View testID="settings-page-sharing">
      <SettingsHeader title={t("settings.page.sharing")} titleTrailing={<SettingsScope machineTestID="sharing-target" />} />
      <If when={target()?.kind === "remote" ? target() : null}>
        {(env) => <SettingGroup><ConnectionPermissions env={env()} /></SettingGroup>}
      </If>
      <If when={relay() || current()?.canConfigureServe}>
        <SettingGroup label={t("sharing.reach", { name: machineName() })} testID="sharing-machine">
          <If when={targetEnv() === LOCAL ? current()?.networkAccess : undefined}>
            {(network) => <NetworkRow envId={targetEnv()} access={network()} machine={machineName()} />}
          </If>
          <If when={current()?.canConfigureServe}>
            <Row entry={rows.tailscale} description={t("sharing.tailscaleHint")} leading={<Glyph kind={tailnetServed() ? "success" : "ring"} />}>
              <Switch
                testID="sharing-tailscale"
                label={rows.tailscale.label()}
                checked={tailnetServed()}
                onChange={(checked) => after(setTailscaleServe(targetEnv(), checked))}
              />
            </Row>
          </If>
          <If when={relay()}>
            <ConnectRows envId={targetEnv()} host={host} />
          </If>
        </SettingGroup>
      </If>
      <If when={hasPermission(targetEnv(), "accessRead")} else={
        <SettingGroup><Row entry={rows.target} title={target()?.connection === "online" ? t("sharing.noAccessHint") : t("settings.targetOffline")} testID="sharing-no-access" /></SettingGroup>
      }>
        <If when={access.loading() || (current() && !current()?.error)} else={
          <SettingGroup>
            <Row entry={rows.target} title={failureText(current()?.error)} description={t("sharing.noAccessHint")} testID="sharing-no-access" />
          </SettingGroup>
        }>
          <Target entry={rows.clients}>
            <SettingGroup
              label={t("sharing.clients")}
              testID="sharing-clients"
              trailing={
                <If when={current()?.canManageDevices || (access.loading() && canInvite())}>
                  <If when={others().length > 0}>
                    <Target entry={rows.revokeOthers}>
                      <Button label={rows.revokeOthers.label()} onPress={() => after(revokeOtherClients(targetEnv()))} testID="sharing-revoke-others" />
                    </Target>
                  </If>
                  <Target entry={rows.create}>
                    <Button variant="outline" icon="plus" label={rows.create.label()} disabled={!current()?.canManageDevices} onPress={() => creating.set(targetEnv())} testID="sharing-create" />
                  </Target>
                </If>
              }
            >
              <If when={access.loading()}><SettingBlock><SkeletonBar class="h-2 w-36" /></SettingBlock></If>
              <If when={current() && count() === 0}><SettingRow title={t("sharing.noClients")} description={t("sharing.noClientsHint")} testID="sharing-clients-empty" /></If>
              <If when={current() && count() > 0}>
                <Each of={connectDevices.pending()} key={(device) => device.key}>
                  {(device) => <ConnectDeviceRow envId={targetEnv()} device={device()} host={host} revoke={connectDevices.revoke} />}
                </Each>
                <Each of={current()?.links ?? []} key={(link) => link.id}>
                  {(link) => <LinkRow envId={targetEnv()} manage={current()?.canManageDevices === true} link={link()} />}
                </Each>
                <Each of={current()?.clients ?? []} key={(client) => client.id}>
                  {(client) => <ClientRow envId={targetEnv()} manage={current()?.canManageDevices === true} client={client()} />}
                </Each>
                <Each of={connectDevices.approved()} key={(device) => device.key}>
                  {(device) => <ConnectDeviceRow envId={targetEnv()} device={device()} host={host} revoke={connectDevices.revoke} />}
                </Each>
              </If>
            </SettingGroup>
          </Target>
          <RevokeDeviceDialog request={connectDevices.revoking()} host={host} onClose={() => connectDevices.revoking.set(null)} />
        </If>
      </If>
      <If when={creating() === targetEnv() && canInvite() ? creating() : null}>
        {(envId) => <CreateLinkDialog envId={envId()} onClose={() => creating.set(null)} />}
      </If>
    </View>
  );
}
