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
import { watch } from "../../../lib/reactive";
import { Button } from "../../../ui/Button";
import { Select } from "../../../ui/Select";
import { SettingBlock, SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { Switch } from "../../../ui/Switch";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { Row, settingText, Target } from "../rows";

const rows = {
  target: settingText("sharing.environment"),
  endpoints: settingText("sharing.endpoints", { keywords: ["lan", "address", "url"] }),
  tailscale: settingText("sharing.tailscale", { keywords: ["tailscale", "https", "serve"] }),
  create: settingText("sharing.create", { aliases: ["sharing.links"], keywords: ["pair", "qr", "invite", "code"] }),
  clients: settingText("sharing.clients", { keywords: ["device", "revoke", "session"] }),
  revokeOthers: settingText("sharing.revokeOthers"),
  connect: settingText("connect.title", { scope: "host", keywords: ["relay", "tunnel", "cloudflare"] }),
  approval: settingText("connect.requireApproval"),
};

export const sharingRows = () => [rows.target, rows.endpoints, rows.tailscale, rows.create, rows.clients, rows.revokeOthers, rows.connect, rows.approval];

type Access = "standard" | "readOnly";

const endpointStates: Record<EndpointState, () => string> = {
  ready: () => t("sharing.endpoint.ready"),
  httpsPending: () => t("sharing.endpoint.httpsPending"),
  loopback: () => t("sharing.endpoint.loopback"),
};

const selectedEnv = signal(LOCAL);
const revision = signal(0);
const issued = signal<{ envId: string; link: IssuedPairingLink } | null>(null);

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

function CreateLink(props: { envId: string; canServe: boolean }) {
  const label = signal("");
  const access = signal<Access>("standard");
  const busy = signal(false);
  const error = signal<string | null>(null);
  const create = async () => {
    busy.set(true);
    error.set(null);
    try {
      const link = await createPairingLink(props.envId, {
        label: label().trim() || null,
        readOnly: access() === "readOnly",
        scopes: null,
        ttlSeconds: null,
        tailscale: false,
      });
      if (link.error) error.set(failureText(link.error));
      else {
        issued.set({ envId: props.envId, link });
        label.set("");
        refresh();
      }
    } catch {
      error.set(failureText(null));
    } finally {
      busy.set(false);
    }
  };
  return (
    <SettingBlock testID="sharing-create">
      <View class="gap-2">
        <View class="flex-row flex-wrap items-center gap-2">
          <TextField
            testID="sharing-label"
            label={t("sharing.label")}
            placeholder={t("sharing.labelPlaceholder")}
            value={label()}
            onEdit={(value) => label.set(value)}
          />
          <Select<Access>
            testID="sharing-access"
            label={t("sharing.access")}
            value={access()}
            options={[
              { value: "standard", label: t("sharing.access.standard"), description: t("sharing.access.standardHint") },
              { value: "readOnly", label: t("sharing.access.readOnly"), description: t("sharing.access.readOnlyHint") },
            ]}
            onChange={(value) => access.set(value)}
          />
          <Button variant="solid" icon="plus" label={t("sharing.create")} busy={busy()} disabled={busy()} onPress={() => void create()} testID="sharing-create-link" />
        </View>
        <If when={error()}>
          {(message) => <Txt size="small" tone="destructive" testID="sharing-create-error">{message()}</Txt>}
        </If>
        <If when={issued()?.envId === props.envId ? issued()?.link : undefined}>
          {(link) => (
            <View testID="sharing-issued" class="gap-1 rounded-(--radius-row) bg-surface-2 px-2.5 py-2">
              <Txt size="small" tone="3">
                {link().expiresAt ? t("sharing.expiresIn", { duration: formatDuration(Math.max(0, (link().expiresAt ?? 0) - Date.now())) }) : t("sharing.issued")}
              </Txt>
              <Each of={link().endpoints} key={(endpoint) => endpoint.origin}>
                {(endpoint) => <EndpointShare endpoint={endpoint()} code={link().code} />}
              </Each>
              <If when={link().tailnetReason}>
                {(reason) => <Txt size="small" tone="warning">{reason()}</Txt>}
              </If>
            </View>
          )}
        </If>
        <If when={!props.canServe}>
          <Txt size="small" tone="3">{t("sharing.cliHint")}</Txt>
        </If>
      </View>
    </SettingBlock>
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

const tunnelStates: Record<ConnectTunnelState, () => string> = {
  unlinked: () => t("connect.tunnel.unlinked"),
  starting: () => t("connect.tunnel.starting"),
  online: () => t("connect.tunnel.online"),
  recovering: () => t("connect.tunnel.recovering"),
  unavailable: () => t("connect.tunnel.unavailable"),
  unlinkPending: () => t("connect.tunnel.unlinkPending"),
};

const approvalStates: Record<ConnectApprovalState, () => string> = {
  pending: () => t("connect.device.pending"),
  approved: () => t("connect.device.approved"),
  denied: () => t("connect.device.denied"),
};

function ConnectDeviceRow(props: { envId: string; device: ConnectDeviceView; manage: boolean; apply: (pending: Promise<ConnectHostView>) => void }) {
  const name = () => props.device.label ?? t("connect.device.unnamed");
  return (
    <Row
      entry={settingText("connect.devices", { scope: props.device.key, label: name() })}
      title={name()}
      description={[
        approvalStates[props.device.state](),
        props.device.verificationCode ? t("connect.device.code", { code: props.device.verificationCode }) : null,
        formatAge(props.device.requestedAt, Date.now()),
      ].filter((part) => part !== null).join(" · ")}
      testID={`connect-device-${props.device.key}`}
    >
      <If when={props.manage && props.device.state === "pending"}>
        <Button label={t("connect.device.deny")} onPress={() => props.apply(denyConnectDevice(props.envId, props.device.key))} testID={`connect-device-deny-${props.device.key}`} />
        <Button variant="solid" label={t("connect.device.approve")} onPress={() => props.apply(approveConnectDevice(props.envId, props.device.key))} testID={`connect-device-approve-${props.device.key}`} />
      </If>
      <If when={props.manage && props.device.state === "approved"}>
        <Button label={t("sharing.revoke")} onPress={() => props.apply(revokeConnectDevice(props.envId, props.device.key))} testID={`connect-device-revoke-${props.device.key}`} />
      </If>
    </Row>
  );
}

function ConnectHostGroup(props: { envId: string }) {
  const view = signal<ConnectHostView | null>(null);
  const failure = signal<string | null>(null);
  watch(() => ({ envId: props.envId, connection: environmentOf(props.envId)?.connection }), ({ envId }) => {
    const follow = { live: true };
    view.set(null);
    const run = async () => {
      let current = await connectHost(envId);
      while (follow.live) {
        view.set(current);
        if (current.error || !current.revision) return;
        current = await waitConnectHost(envId, current.revision);
      }
    };
    run().catch(() => {
      if (follow.live) failure.set(failureText(null));
    });
    return () => {
      follow.live = false;
    };
  });
  const apply = (pending: Promise<ConnectHostView>) => {
    failure.set(null);
    pending.then((next) => {
      if (next.error) failure.set(failureText(next.error));
      else view.set(next);
    }).catch(() => failure.set(failureText(null)));
  };
  const linked = () => {
    const tunnel = view()?.tunnel;
    return tunnel !== undefined && tunnel !== null && tunnel !== "unlinked";
  };
  return (
    <SettingGroup label={t("connect.title")} testID="sharing-connect">
      <If when={view()} else={<Row entry={rows.connect} title={t("sharing.loading")} />}>
        {(current) => (
          <If when={!current().error} else={<Row entry={rows.connect} title={failureText(current().error)} description={t("connect.hostHint")} testID="sharing-connect-error" />}>
            <Row
              entry={rows.connect}
              title={tunnelStates[current().tunnel ?? "unlinked"]()}
              description={current().origin ?? (linked() ? undefined : t("connect.linkHint"))}
              detail={<If when={failure()}>{(message) => <Txt size="small" tone="destructive">{message()}</Txt>}</If>}
              testID="sharing-connect-state"
            >
              <If when={current().canLink}>
                <If when={linked()} else={
                  <Button variant="outline" label={t("connect.link")} onPress={() => apply(linkConnectHost(props.envId))} testID="sharing-connect-link" />
                }>
                  <Button label={t("connect.unlinkHost")} onPress={() => apply(unlinkConnectHost(props.envId))} testID="sharing-connect-unlink" />
                </If>
              </If>
            </Row>
            <If when={linked()}>
              <Row entry={rows.approval} description={t("connect.requireApprovalHint")}>
                <Switch
                  testID="sharing-connect-approval"
                  label={rows.approval.label()}
                  checked={current().requireApproval}
                  disabled={!current().canChangePolicy}
                  onChange={(checked) => apply(setConnectApproval(props.envId, checked))}
                />
              </Row>
              <Each of={current().devices} key={(device) => device.key}>
                {(device) => <ConnectDeviceRow envId={props.envId} device={device()} manage={current().canManageDevices} apply={apply} />}
              </Each>
            </If>
          </If>
        )}
      </If>
    </SettingGroup>
  );
}

export function SharingPage() {
  const access = resource(() => ({ envId: targetEnv(), revision: revision(), online: environmentOf(targetEnv())?.connection }), ({ envId }) => hostAccess(envId));
  const current = () => (access.loading() ? undefined : access());
  const tailnetServed = () => current()?.endpoints.some((endpoint) => isTailnet(endpoint.origin)) ?? false;
  const activeClients = () => (current()?.clients ?? []).filter((client) => client.revokedAt == null);
  const others = () => activeClients().filter((client) => !client.current);
  return (
    <View testID="settings-page-sharing">
      <SettingsHeader title={t("settings.page.sharing")} description={t("sharing.hint")} />
      <If when={environments().length > 1}>
        <SettingGroup label={t("sharing.environment")}>
          <Row entry={rows.target} title={t("sharing.environment")}>
            <Select
              testID="sharing-target"
              label={t("sharing.environment")}
              value={targetEnv()}
              options={environments().map((env) => ({ value: env.envId, label: environmentName(env) }))}
              onChange={(value) => {
                selectedEnv.set(value);
                issued.set(null);
              }}
            />
          </Row>
        </SettingGroup>
      </If>
      <If when={current()} else={<SettingGroup><Row entry={rows.target} title={access.loading() ? t("sharing.loading") : failureText(null)} /></SettingGroup>}>
        {(view) => (
          <If when={!view().error} else={
            <SettingGroup>
              <Row entry={rows.target} title={failureText(view().error)} description={t("sharing.noAccessHint")} testID="sharing-no-access" />
            </SettingGroup>
          }>
            <SettingGroup label={t("sharing.endpoints")} testID="sharing-endpoints">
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
            </SettingGroup>
            <SettingGroup
              label={t("sharing.links")}
              testID="sharing-links"
            >
              <CreateLink envId={targetEnv()} canServe={view().canConfigureServe} />
              <Each of={view().links} key={(link) => link.id}>
                {(link) => <LinkRow envId={targetEnv()} link={link()} />}
              </Each>
            </SettingGroup>
            <ConnectHostGroup envId={targetEnv()} />
            <SettingGroup
              label={t("sharing.clients")}
              testID="sharing-clients"
              trailing={
                <If when={others().length > 0}>
                  <Target entry={rows.revokeOthers}>
                    <Button label={rows.revokeOthers.label()} onPress={() => after(revokeOtherClients(targetEnv()))} testID="sharing-revoke-others" />
                  </Target>
                </If>
              }
            >
              <If when={view().clients.length > 0} else={<Row entry={rows.clients} title={t("sharing.noClients")} description={t("sharing.noClientsHint")} />}>
                <Each of={view().clients} key={(client) => client.id}>
                  {(client) => <ClientRow envId={targetEnv()} client={client()} />}
                </Each>
              </If>
            </SettingGroup>
          </If>
        )}
      </If>
    </View>
  );
}
