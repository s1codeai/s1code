import { Image, resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge, formatDuration } from "../../../i18n/format";
import { askConfirm } from "../../../shared/confirm";
import { copyText, reportAsync } from "../../../shared/feedback";
import { failureText } from "../../../shared/failures";
import { environmentName } from "../../../shared/names";
import {
  createPairingLink,
  hostAccess,
  revokeAuthorizedClient,
  revokeOtherClients,
  revokePairingLink,
  setTailscaleServe,
} from "../../../store/environments";
import { environmentOf, environments, LOCAL } from "../../../store/session";
import type {
  ActionResult,
  AuthorizedClientView,
  ConnectApprovalState,
  ConnectDeviceView,
  ConnectHostView,
  ConnectTunnelState,
  EndpointState,
  IssuedPairingLink,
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
import { Segmented } from "../../../ui/Segmented";
import { Select } from "../../../ui/Select";
import { SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { Switch } from "../../../ui/Switch";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { Row, settingText, Target } from "../rows";
import { openAccount } from "../../environments/Account";
import { signedIn, signIn } from "../../environments/accountState";
import { refreshCloudEnvironments, useCloudEnvironments } from "../../environments/CloudRows";
import { type LinkFailure, LinkFailureNotice, TunnelUsage } from "../../environments/TunnelUsage";
import { togglePinned } from "../../environments/actions";
import { openRenameDialog } from "../../environments/RenameDialog";
import { Menu, MenuIconTrigger, MenuItem } from "../../../ui/Menu";

const rows = {
  target: settingText("sharing.environment"),
  endpoints: settingText("sharing.endpoints", { keywords: ["lan", "address", "url"] }),
  tailscale: settingText("sharing.tailscale", { keywords: ["tailscale", "https", "serve"] }),
  create: settingText("sharing.create", { aliases: ["sharing.links"], keywords: ["pair", "qr", "invite", "code"] }),
  clients: settingText("sharing.clients", { keywords: ["device", "revoke", "session"] }),
  revokeOthers: settingText("sharing.revokeOthers"),
  connect: settingText("connect.title", { scope: "host", keywords: ["relay", "tunnel", "cloudflare"] }),
  approval: settingText("connect.requireApproval"),
  devices: settingText("connect.devices", { keywords: ["approve", "device"] }),
};

export const sharingRows = () => [rows.target, rows.endpoints, rows.tailscale, rows.create, rows.clients, rows.revokeOthers, rows.connect, rows.approval, rows.devices];

type Access = "standard" | "readOnly";

const endpointStates: Record<EndpointState, () => string> = {
  ready: () => t("sharing.endpoint.ready"),
  httpsPending: () => t("sharing.endpoint.httpsPending"),
  loopback: () => t("sharing.endpoint.loopback"),
};

const selectedEnv = signal(LOCAL);
const revision = signal(0);

const targetEnv = () => (environmentOf(selectedEnv()) ? selectedEnv() : LOCAL);
const refresh = () => revision.update((value) => value + 1);

function after(pending: Promise<ActionResult>) {
  reportAsync(pending.then((result) => {
    refresh();
    return result;
  }));
}

const isTailnet = (origin: string) => /\.ts\.net(?::\d+)?$/.test(new URL(origin).host);

function EndpointShare(props: { endpoint: PairingEndpointView; code: string | null | undefined }) {
  const showQr = signal(false);
  return (
    <View testID="sharing-issued-endpoint" class="gap-1.5 py-1">
      <View class="flex-row flex-wrap items-center gap-2">
        <View class="min-w-0 flex-1">
          <Txt size="code" tone="1" lines={1} shrink>{props.endpoint.origin}</Txt>
          <Txt size="small" tone={props.endpoint.state === "ready" ? "3" : "warning"}>{endpointStates[props.endpoint.state]()}</Txt>
        </View>
        <Button label={t("sharing.copyLink")} icon="copy" onPress={() => copyText(props.endpoint.link)} testID="sharing-copy-link" />
        <If when={props.code}>
          {(code) => <Button label={t("sharing.copyCode")} onPress={() => copyText(code())} testID="sharing-copy-code" />}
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

function CreateLinkDialog(props: { envId: string; canServe: boolean; onClose: () => void }) {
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
          <If when={!props.canServe}>
            <Txt size="small" tone="3">{t("sharing.cliHint")}</Txt>
          </If>
          <If when={error()}>
            {(message) => <Txt size="small" tone="destructive" testID="sharing-create-error">{message()}</Txt>}
          </If>
        </View>
      }>
        {(issuedLink) => (
          <View testID="sharing-issued" class="gap-1">
            <Txt size="small" tone="3">
              {issuedLink().expiresAt ? t("sharing.expiresIn", { duration: formatDuration(Math.max(0, (issuedLink().expiresAt ?? 0) - Date.now())) }) : t("sharing.issued")}
            </Txt>
            <Each of={issuedLink().endpoints} key={(endpoint) => endpoint.origin}>
              {(endpoint) => <EndpointShare endpoint={endpoint()} code={issuedLink().code} />}
            </Each>
            <If when={issuedLink().tailnetReason}>
              {(reason) => <Txt size="small" tone="warning">{reason()}</Txt>}
            </If>
          </View>
        )}
      </If>
    </Dialog>
  );
}

function LinkRow(props: { envId: string; link: PairingLinkView }) {
  return (
    <Row
      entry={settingText("sharing.links", { scope: props.link.id, label: props.link.label ?? t("sharing.link") })}
      title={props.link.label ?? t("sharing.link")}
      description={t("sharing.linkMeta", {
        expires: formatDuration(Math.max(0, props.link.expiresAt - Date.now())),
        scopes: props.link.scopes.length,
      })}
      testID={`sharing-link-${props.link.id}`}
    >
      <Button label={t("sharing.revoke")} onPress={() => after(revokePairingLink(props.envId, props.link.id))} testID={`sharing-link-revoke-${props.link.id}`} />
    </Row>
  );
}

function ClientRow(props: { envId: string; client: AuthorizedClientView }) {
  const revoke = async () => {
    const accepted = await askConfirm({
      title: t("sharing.revokeTitle"),
      target: { icon: "cloud", name: props.client.name },
      body: props.client.current ? t("sharing.revokeCurrentBody") : t("sharing.revokeBody"),
      action: t("sharing.revoke"),
      destructive: true,
    });
    if (accepted) after(revokeAuthorizedClient(props.envId, props.client.id));
  };
  const seen = () => (props.client.connected ? t("sharing.connected") : t("sharing.lastSeen", { age: formatAge(props.client.lastSeenAt, Date.now()) }));
  return (
    <Row
      entry={settingText("sharing.clients", { scope: props.client.id, label: props.client.name })}
      title={props.client.current ? t("sharing.thisDevice", { name: props.client.name }) : props.client.name}
      description={t("sharing.clientMeta", {
        paired: formatAge(props.client.pairedAt, Date.now()),
        seen: seen(),
        scopes: props.client.scopes.length,
      })}
      testID={`sharing-client-${props.client.id}`}
    >
      <If when={props.client.revokedAt == null} else={<Txt size="small" tone="3">{t("sharing.revoked")}</Txt>}>
        <Button label={t("sharing.revoke")} onPress={() => void revoke()} testID={`sharing-client-revoke-${props.client.id}`} />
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
  watch(() => ({ envId: envId(), connection: environmentOf(envId())?.connection }), ({ envId: target }) => {
    const follow = { live: true };
    view.set(null);
    failure.set(null);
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
    pending.then((next) => {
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

function ConnectRows(props: { envId: string; host: ConnectHostState }) {
  const cloud = useCloudEnvironments();
  const current = () => props.host.view();
  const linked = () => isLinked(current());
  const description = () => {
    const view = current();
    if (!view) return t("sharing.loading");
    if (view.error) return t("connect.hostHint");
    if (!signedIn() && !linked()) return t("connect.host.signedOut");
    return connectDescriptions[view.tunnel ?? "unlinked"]();
  };
  const toggle = (on: boolean) => props.host.apply(on ? linkConnectHost(props.envId) : unlinkConnectHost(props.envId));
  return (
    <>
      <Row
        entry={rows.connect}
        title={t("connect.title")}
        description={description()}
        detail={
          <>
            <If when={linked() ? current()?.origin : undefined}>
              {(origin) => <Txt size="code" tone="3" lines={1} shrink testID="sharing-connect-origin">{origin()}</Txt>}
            </If>
            <If when={signedIn() && linked() ? cloud.loaded() : undefined}>
              {(list) => <TunnelUsage used={list().tunnelsInUse} limit={list().tunnelLimit} />}
            </If>
            <LinkFailureNotice failure={props.host.failure()} onManage={openAccount} testID="sharing-connect-error" />
          </>
        }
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
                disabled={!view().canLink || view().tunnel === "unlinkPending" || view().tunnel === "starting"}
                onChange={toggle}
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
            disabled={!current()?.canChangePolicy}
            onChange={(checked) => props.host.apply(setConnectApproval(props.envId, checked))}
          />
        </Row>
      </If>
    </>
  );
}

const approvalStates: Record<ConnectApprovalState, (device: ConnectDeviceView) => string> = {
  pending: (device) => t("connect.device.waiting", { code: device.verificationCode ?? "" }),
  approved: (device) => t("connect.device.trusted", { code: device.verificationCode ?? "", age: formatAge(device.requestedAt, Date.now()) }),
  denied: () => t("connect.device.denied"),
};

function RevokeDeviceDialog(props: { request: { envId: string; device: ConnectDeviceView } | null; host: ConnectHostState; onClose: () => void }) {
  const requireApproval = signal(true);
  const revoke = () => {
    const request = props.request;
    if (!request) return;
    props.host.apply(revokeConnectDevice(request.envId, request.device.key).then(async (view) =>
      view.error || !requireApproval() ? view : setConnectApproval(request.envId, true)));
    props.onClose();
  };
  return (
    <Dialog
      testID="connect-revoke-dialog"
      open={props.request !== null}
      title={t("connect.revokeTitle")}
      dismissLabel={t("common.cancel")}
      onOpen={() => requireApproval.set(true)}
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

function ConnectDevices(props: { envId: string; host: ConnectHostState }) {
  const revoking = signal<{ envId: string; device: ConnectDeviceView } | null>(null);
  const view = () => props.host.view();
  const devices = () => (view()?.devices ?? []).filter((device) => device.state !== "denied");
  const revoke = (device: ConnectDeviceView) => {
    if (view()?.requireApproval) props.host.apply(revokeConnectDevice(props.envId, device.key));
    else revoking.set({ envId: props.envId, device });
  };
  return (
    <If when={isLinked(view()) && view()?.canManageDevices}>
      <SettingGroup label={t("connect.devices")} testID="sharing-connect-devices">
        <If when={devices().length > 0} else={<Row entry={rows.devices} title={t("connect.device.none")} />}>
          <Each of={devices()} key={(device) => device.key}>
            {(device) => (
              <Row
                entry={settingText("connect.devices", { scope: device().key, label: device().label ?? t("connect.device.unnamed") })}
                title={device().label ?? t("connect.device.unnamed")}
                description={approvalStates[device().state](device())}
                testID={`connect-device-${device().key}`}
              >
                <If when={device().state === "pending"} else={
                  <Button label={t("sharing.revoke")} onPress={() => revoke(device())} testID={`connect-device-revoke-${device().key}`} />
                }>
                  <Button label={t("connect.device.deny")} onPress={() => props.host.apply(denyConnectDevice(props.envId, device().key))} testID={`connect-device-deny-${device().key}`} />
                  <Button variant="solid" label={t("connect.device.approve")} onPress={() => props.host.apply(approveConnectDevice(props.envId, device().key))} testID={`connect-device-approve-${device().key}`} />
                </If>
              </Row>
            )}
          </Each>
        </If>
        <RevokeDeviceDialog request={revoking()} host={props.host} onClose={() => revoking.set(null)} />
      </SettingGroup>
    </If>
  );
}

export function showSharingFor(envId: string) {
  selectedEnv.set(envId);
}

export function SharingPage() {
  const access = resource(() => ({ envId: targetEnv(), revision: revision(), online: environmentOf(targetEnv())?.connection }), ({ envId }) => hostAccess(envId));
  const host = useConnectHost(targetEnv);
  const creating = signal<{ envId: string; canServe: boolean } | null>(null);
  const current = () => (access.loading() ? undefined : access());
  const tailnetServed = () => current()?.endpoints.some((endpoint) => isTailnet(endpoint.origin)) ?? false;
  const activeClients = () => (current()?.clients ?? []).filter((client) => client.revokedAt == null);
  const others = () => activeClients().filter((client) => !client.current);
  const machineName = () => {
    const env = environmentOf(targetEnv());
    return env ? environmentName(env) : t("sharing.thisMachine");
  };
  return (
    <View testID="settings-page-sharing">
      <SettingsHeader title={t("settings.page.sharing")} description={t("sharing.hint")} />
      <If when={environments().length > 1}>
        <View class="flex-row items-center gap-2 px-2 pt-5">
          <Txt size="small" tone="3">{t("sharing.showingFor")}</Txt>
          <Select
            testID="sharing-target"
            label={t("sharing.environment")}
            value={targetEnv()}
            options={environments().map((env) => ({
              value: env.envId,
              label: environmentName(env),
              description: env.connection === "online" ? undefined : t("sharing.offline"),
            }))}
            onChange={(value) => selectedEnv.set(value)}
          />
        </View>
      </If>
      <If when={current()} else={<SettingGroup><Row entry={rows.target} title={access.loading() ? t("sharing.loading") : failureText(null)} /></SettingGroup>}>
        {(view) => (
          <If when={!view().error} else={
            <SettingGroup>
              <Row entry={rows.target} title={failureText(view().error)} description={t("sharing.noAccessHint")} testID="sharing-no-access" />
            </SettingGroup>
          }>
            <SettingGroup
              label={machineName()}
              testID="sharing-machine"
              trailing={
                <If when={environmentOf(targetEnv())}>
                  {(env) => (
                    <Menu label={t("remote.more")} align="end" width="narrow"
                      trigger={<MenuIconTrigger icon="more" size={24} iconSize={14} label={t("remote.more")} testID="sharing-machine-menu" />}>
                      <MenuItem icon={env().pinned ? "unpin" : "pin"} label={env().pinned ? t("env.unpin") : t("env.pin")} onSelect={() => togglePinned(env())} />
                      <MenuItem icon="rename" label={t("env.rename.action")} onSelect={() => openRenameDialog(env().envId)} testID="sharing-machine-rename" />
                    </Menu>
                  )}
                </If>
              }
            >
              <Each of={view().endpoints} key={(endpoint) => endpoint.origin}>
                {(endpoint) => (
                  <Row entry={rows.endpoints} title={endpoint().origin} description={endpointStates[endpoint().state]()} />
                )}
              </Each>
              <If when={view().canConfigureServe}>
                <Row entry={rows.tailscale} description={t("sharing.tailscaleHint")}>
                  <Switch
                    testID="sharing-tailscale"
                    label={rows.tailscale.label()}
                    checked={tailnetServed()}
                    onChange={(checked) => after(setTailscaleServe(targetEnv(), checked))}
                  />
                </Row>
              </If>
              <ConnectRows envId={targetEnv()} host={host} />
            </SettingGroup>
            <SettingGroup
              label={t("sharing.clients")}
              testID="sharing-clients"
              trailing={
                <View class="flex-row items-center gap-1.5">
                  <If when={others().length > 0}>
                    <Target entry={rows.revokeOthers}>
                      <Button label={rows.revokeOthers.label()} onPress={() => after(revokeOtherClients(targetEnv()))} testID="sharing-revoke-others" />
                    </Target>
                  </If>
                  <Target entry={rows.create}>
                    <Button variant="outline" icon="plus" label={rows.create.label()} onPress={() => creating.set({ envId: targetEnv(), canServe: view().canConfigureServe })} testID="sharing-create" />
                  </Target>
                </View>
              }
            >
              <If when={view().links.length + view().clients.length > 0} else={<Row entry={rows.clients} title={t("sharing.noClients")} testID="sharing-clients-empty" />}>
                <Each of={view().links} key={(link) => link.id}>
                  {(link) => <LinkRow envId={targetEnv()} link={link()} />}
                </Each>
                <Each of={view().clients} key={(client) => client.id}>
                  {(client) => <ClientRow envId={targetEnv()} client={client()} />}
                </Each>
              </If>
            </SettingGroup>
            <ConnectDevices envId={targetEnv()} host={host} />
          </If>
        )}
      </If>
      <If when={creating()}>
        {(target) => <CreateLinkDialog envId={target().envId} canServe={target().canServe} onClose={() => creating.set(null)} />}
      </If>
    </View>
  );
}
