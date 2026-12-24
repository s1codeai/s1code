import { computed, resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge, formatClock, formatWholeSeconds, joinDots, joinSentences, tn } from "../../i18n/format";
import { groupBy } from "../../lib/collections";
import { bridged, task, watch } from "../../lib/reactive";
import { confirmAndRun } from "../../shared/confirm";
import { reportAsync } from "../../shared/feedback";
import { failureText } from "../../shared/failures";
import { machineName } from "../../shared/names";
import {
  approveConnectDevice,
  changingConnectDevice,
  denyConnectDevice,
  revokeConnectDevice,
  withDeviceApproval,
} from "../../store/connect";
import { hostAccess, revokeAuthorizedClient, revokeOtherClients, revokePairingLink } from "../../store/environments";
import { allows, hasPermission, isOnline, LOCAL } from "../../store/session";
import type {
  ActionResult,
  AuthorizedClientView,
  ConnectApprovalState,
  ConnectDeviceView,
  ConnectHostView,
  EnvironmentView,
  PairingChoices,
  PairingLinkView,
} from "../../store/types";
import { Button } from "../../ui/Button";
import { Checkbox } from "../../ui/Checkbox";
import { Dialog } from "../../ui/Dialog";
import { Glyph } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { disclosure, Reveal } from "../../ui/motion";
import { AddRow, RowEnd, SettingBlock, SettingGroup, SettingRow } from "../../ui/Setting";
import { SkeletonBar } from "../../ui/Skeleton";
import { errorStatus, StatusLine } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { targetRow } from "../settings/navigation";
import { prefs } from "../settings/prefs";
import { Row, settingText, Target } from "../settings/rows";
import { SettingDisclosure } from "../settings/SettingDisclosure";
import { accessRevision, refreshAccess } from "./accessRevision";
import { type ConnectHostState, connectHostState, isLinked, restartingHere } from "./connectHost";
import { accessHint, accessLabels } from "./LinkedMachines";
import { localEnvironmentAvailable } from "./LocalEnvironment";
import { CreateLinkDialog, linkClock } from "./PairingInvite";
import { GrantedScopes } from "./PairingPermissions";
import { accessNames } from "./Permissions";

const rows = {
  create: settingText("sharing.invite", { aliases: ["sharing.create", "sharing.links"], keywords: ["pair", "qr", "invite", "code", "phone"] }),
  clients: settingText("sharing.clients", { aliases: ["connect.devices", "sharing.revokeOthers"], keywords: ["device", "revoke", "session", "approve"] }),
};

export function accessRows(envId: string) {
  const canManage = envId !== LOCAL || localEnvironmentAvailable();
  return [
    ...(isOnline(envId) ? [rows.clients] : []),
    ...(canManage && hasPermission(envId, "accessWrite") ? [rows.create] : []),
  ];
}

function refreshed(pending: Promise<ActionResult>): Promise<ActionResult> {
  return pending.then((result) => {
    refreshAccess();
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
      return joinSentences([scope, t("sharing.connectAgain")]);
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
  const refused = () => {
    const failed = attempted() ? props.host.failure() : null;
    return failed ? failureText(failed.code) : undefined;
  };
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
      status={refused() ? <StatusLine status={errorStatus(refused(), { testID: "connect-revoke-error" })} multiline /> : undefined}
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

const decide = (decision: Promise<ConnectHostView>) => void reportAsync(decision.then((view) => ({ ok: !view.error, code: view.error })));

function useConnectDevices(envId: () => string, host: ConnectHostState) {
  const revoking = signal<{ envId: string; device: ConnectDeviceView } | null>(null);
  const view = () => host.view();
  const manageable = () => isLinked(view()) && view()?.canManageDevices === true;
  const devices = () => (manageable() ? (view()?.devices ?? []).filter((device) => device.state !== "denied") : []);
  const revoke = (device: ConnectDeviceView) => {
    if (view()?.requireApproval) decide(revokeConnectDevice(envId(), device.key));
    else revoking.set({ envId: envId(), device });
  };
  return {
    revoking,
    revoke,
    pending: () => devices().filter((device) => device.state === "pending"),
    approved: () => devices().filter((device) => device.state !== "pending"),
  };
}

function ConnectDeviceRow(props: { envId: string; device: ConnectDeviceView; revoke: (device: ConnectDeviceView) => void }) {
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
        <Button label={t("connect.device.deny")} disabled={busy()} busy={action() === "deny"} onPress={() => decide(denyConnectDevice(props.envId, props.device.key))} testID={`connect-device-deny-${props.device.key}`} />
        <Button variant="solid" label={t("connect.device.approve")} disabled={busy()} busy={action() === "approve"} onPress={() => decide(approveConnectDevice(props.envId, props.device.key))} testID={`connect-device-approve-${props.device.key}`} />
      </If>
    </Row>
  );
}

export function useHostAccess(env: () => EnvironmentView) {
  const envId = () => env().envId;
  const readable = () => hasPermission(envId(), "accessRead");
  const access = resource(() => readable() && {
    envId: envId(), revision: accessRevision(), manage: env().permissions?.accessWrite,
  }, (request) => hostAccess(request.envId));
  const current = () => readable() ? access() : undefined;
  return {
    view: bridged(current, () => restartingHere(envId()) || (readable() && !current())),
    loading: access.loading,
  };
}

export type HostAccess = ReturnType<typeof useHostAccess>;

const revokeOthers = (env: EnvironmentView) => confirmAndRun({
  title: t("sharing.revokeOthersTitle"),
  target: { icon: "laptop", name: machineName(env) },
  body: t("sharing.revokeOthersBody"),
  action: t("sharing.revoke"),
  destructive: true,
}, () => refreshed(revokeOtherClients(env.envId)));

export function DeviceAccess(props: { env: EnvironmentView; access: HostAccess }) {
  const envId = () => props.env.envId;
  const local = () => envId() === LOCAL;
  const host = connectHostState(envId);
  const connectDevices = useConnectDevices(envId, host);
  const canInvite = () => allows(props.env, props.env.permissions?.level ? "accessWrite" : "accessRead");
  const creating = signal<{ envId: string; choices: PairingChoices } | null>(null);
  const current = () => props.access.view();
  const manage = () => current()?.canManageDevices === true;
  const invite = () => {
    const view = current();
    if (!props.access.loading() && view?.canManageDevices && canInvite()) creating.set({ envId: envId(), choices: view.pairing });
  };
  const active = () => (current()?.clients ?? []).filter((client) => client.revokedAt == null);
  const byName = computed(() => groupBy(active(), (client) => client.name));
  const revoked = () => (current()?.clients ?? []).filter((client) => client.revokedAt != null);
  const others = () => active().filter((client) => !client.current);
  const now = linkClock(() => (current()?.links ?? []).reduce((until, link) => Math.max(until, link.expiresAt), 0));
  const links = () => (current()?.links ?? []).filter((link) => link.expiresAt > now());
  const count = () => active().length + connectDevices.approved().length;
  const waiting = () => connectDevices.pending().length;
  const refused = () => current()?.error;
  const denied = () => !allows(props.env, "accessRead") || !!refused();
  const fromBrowser = () => local() && !localEnvironmentAvailable() && refused() === "localOwnerRequired";
  const checking = () => props.access.loading() && !current();
  const addRow = () => (
    <If when={canInvite() && (manage() || checking())}>
      <Target entry={rows.create}><AddRow label={rows.create.label()} disabled={!manage()} onPress={invite} testID="sharing-create" /></Target>
    </If>
  );
  const devices = () => (
    <If when={!denied()} else={
      <SettingRow title={fromBrowser() || !refused() ? t("machines.noAccess") : failureText(refused())}
        description={fromBrowser() ? t("sharing.manageOnHost") : t("sharing.noAccessHint")} testID="sharing-no-access" />
    }>
      <If when={checking()}><SettingBlock><SkeletonBar class="h-2 w-36" /></SettingBlock></If>
      <Each of={connectDevices.pending()} key={(device) => device.key}>
        {(device) => <ConnectDeviceRow envId={envId()} device={device()} revoke={connectDevices.revoke} />}
      </Each>
      <Each of={active()} key={(client) => client.id}>
        {(client) => <ClientRow envId={envId()} manage={manage()} client={client()}
          sameName={(byName().get(client().name)?.length ?? 0) > 1} />}
      </Each>
      <Each of={connectDevices.approved()} key={(device) => device.key}>
        {(device) => <ConnectDeviceRow envId={envId()} device={device()} revoke={connectDevices.revoke} />}
      </Each>
      <Each of={links()} key={(link) => link.id}>
        {(link) => <LinkRow envId={envId()} manage={manage()} link={link()} now={now()} />}
      </Each>
      {addRow()}
      <If when={manage() && others().length + links().length > 1}>
        <AddRow icon="trash" label={t("sharing.revokeOthers")} onPress={() => void revokeOthers(props.env)} testID="sharing-revoke-others" />
      </If>
      <If when={revoked().length > 0}>
        <SettingDisclosure title={t("sharing.pastAccess", { count: revoked().length })} testID="sharing-past">
          <Each of={revoked()} key={(client) => client.id}>
            {(client) => <ClientRow envId={envId()} manage={false} client={client()} />}
          </Each>
        </SettingDisclosure>
      </If>
    </If>
  );
  return (
    <If when={isOnline(envId())}>
      <Target entry={rows.clients}>
        <If when={local()} else={
          <View testID="sharing-clients"><If when={!denied()} else={devices()}><SettingDisclosure title={rows.clients.label()} testID="sharing-devices"
            targeted={targetRow() === rows.clients.id || targetRow() === rows.create.id || waiting() > 0}
            dense={false} status={<If when={waiting() > 0} else={<Txt size="small" tone="3" lines={1}>{current() ? tn("sharing.devices", count()) : ""}</Txt>}>
              <Glyph kind="warning" /><Txt size="small" tone="2" lines={1}>{t("sharing.waiting", { count: waiting() })}</Txt>
            </If>}>
            {devices()}
          </SettingDisclosure></If></View>
        }>
          <SettingGroup label={rows.clients.label()} testID="sharing-clients">
            {devices()}
          </SettingGroup>
        </If>
      </Target>
      <RevokeDeviceDialog request={connectDevices.revoking()} host={host} onClose={() => connectDevices.revoking.set(null)} />
      <If when={creating()?.envId === envId() && canInvite() ? creating() : null}>
        {(target) => <CreateLinkDialog envId={target().envId} name={machineName(props.env)} choices={target().choices} refresh={refreshAccess} onClose={() => creating.set(null)} />}
      </If>
    </If>
  );
}
