import { computed, resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatClock, formatWholeSeconds, joinDots, tn } from "../../i18n/format";
import { bridged, task } from "../../lib/reactive";
import { confirmAndRun } from "../../shared/confirm";
import { reportAsync } from "../../shared/feedback";
import { failureText } from "../../shared/failures";
import { machineName } from "../../shared/names";
import { approveConnectDevice, changingConnectDevice, denyConnectDevice, setConnectApproval } from "../../store/connect";
import { hostAccess, removeDevice, revokeOtherClients, revokePairingLink, setDeviceAccess } from "../../store/environments";
import { allows, hasPermission, isOnline, LOCAL } from "../../store/session";
import type {
  AccessDeviceView,
  AccessLevel,
  ActionResult,
  ConnectDeviceView,
  ConnectHostView,
  EnvironmentView,
  PairingChoices,
  PairingLinkView,
  PairingScope,
} from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Glyph } from "../../ui/Glyph";
import { IconButton } from "../../ui/IconButton";
import { disclosure } from "../../ui/motion";
import { Select } from "../../ui/Select";
import { AddRow, RowEnd, SettingGroup, SettingRow } from "../../ui/Setting";
import { errorStatus, StatusLine } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { SkeletonRows } from "../../ui/Skeleton";
import { targetRow } from "../settings/navigation";
import { prefs } from "../settings/prefs";
import { Row, SelectRow, settingText, Target } from "../settings/rows";
import { SettingDisclosure } from "../settings/SettingDisclosure";
import { accessRevision, refreshAccess } from "./accessRevision";
import { connectHostState, isLinked, restartingHere } from "./connectHost";
import { localEnvironmentAvailable } from "./LocalEnvironment";
import { CreateLinkDialog, linkClock } from "./PairingInvite";
import { GrantedScopes, pairingPermissions, PermissionPicker } from "./PairingPermissions";
import { accessNames } from "./Permissions";
import { useAim } from "./waySwitches";

const rows = {
  create: settingText("sharing.invite", { aliases: ["sharing.create", "sharing.links"], keywords: ["pair", "qr", "invite", "code", "phone"] }),
  clients: settingText("sharing.clients", { aliases: ["connect.devices", "sharing.removeAll"], keywords: ["device", "revoke", "remove", "session", "approve"] }),
  join: settingText("connect.requireApproval", { aliases: ["sharing.clients"], keywords: ["approve", "approval", "批准", "审批"] }),
};

export function accessRows(envId: string) {
  const canManage = envId !== LOCAL || localEnvironmentAvailable();
  return [
    ...(isOnline(envId) ? [rows.clients] : []),
    ...(hasPermission(envId, "relayRead") ? [rows.join] : []),
    ...(canManage && hasPermission(envId, "accessWrite") ? [rows.create] : []),
  ];
}

export function refreshed(pending: Promise<ActionResult>): Promise<ActionResult> {
  return pending.then((result) => {
    refreshAccess();
    return result;
  });
}

function LinkRow(props: { envId: string; manage: boolean; link: PairingLinkView; now: number }) {
  const revoke = task(() => reportAsync(refreshed(revokePairingLink(props.envId, props.link.id))));
  const name = () => props.link.label ?? t("sharing.link");
  return (
    <Row
      entry={settingText("sharing.links", { scope: props.link.id, label: name() })}
      title={name()}
      description={joinDots([
        t("sharing.linkMeta", { expires: formatWholeSeconds(Math.max(1000, props.link.expiresAt - props.now)) }),
        accessNames[props.link.access](),
      ])}
      leading={<Glyph kind="ring" />}
      testID={`sharing-link-${props.link.id}`}
    >
      <If when={props.manage}>
        <RowEnd><IconButton icon="trash" label={t("sharing.removeNamed", { name: name() })} busy={revoke.busy()} disabled={revoke.busy()}
          onPress={() => void revoke()} testID={`sharing-link-revoke-${props.link.id}`} /></RowEnd>
      </If>
    </Row>
  );
}

export const deviceName = (device: { name: string }) => device.name || t("connect.device.unnamed");

const moment = (at: number, date: "always" | "auto" = "always") =>
  formatClock(at, prefs().timeFormat === "12h" ? "12h" : "24h", Date.now(), date);

const addedOn = (device: AccessDeviceView) => t("sharing.deviceSince", { when: moment(device.addedAt) });

function LevelDialog(props: { envId: string; device: AccessDeviceView; choices: PairingChoices; onClose: () => void }) {
  const grant = pairingPermissions(props.choices, props.device);
  const error = signal<string | null>(null);
  const save = task(async () => {
    error.set(null);
    const result = await refreshed(setDeviceAccess(props.envId, props.device.id, grant.selected())).catch(() => null);
    if (result?.ok) props.onClose();
    else error.set(failureText(result?.code));
  });
  return (
    <Dialog open testID="sharing-level-dialog" title={t("sharing.levelOf", { name: deviceName(props.device) })} titleLines={2}
      busy={save.busy()} dismissLabel={t("common.cancel")} onSubmit={() => void save()}
      onOpenChange={(open) => { if (!open) props.onClose(); }}
      status={<StatusLine status={errorStatus(error())} multiline />}
      actions={<Button variant="solid" label={t("sharing.levelSave")} busy={save.busy()} disabled={save.busy() || !grant.selected().length}
        onPress={() => void save()} testID="sharing-level-save" />}>
      <Txt size="small" tone="3" tabular>{addedOn(props.device)}</Txt>
      <PermissionPicker name={deviceName(props.device)} grant={grant} disabled={save.busy()} />
    </Dialog>
  );
}

const levels: AccessLevel[] = ["standard", "readOnly", "custom"];

function DeviceRow(props: { envId: string; manage: boolean; device: AccessDeviceView; choices: PairingChoices | undefined }) {
  const details = disclosure();
  const customizing = signal(false);
  const live = () => props.device.current || props.device.connected;
  const adjustable = () => props.manage && props.device.adjustable && !props.device.current;
  const explained = computed(() => !adjustable() && details.open());
  const remove = () => confirmAndRun({
    title: t("sharing.removeTitle", { name: deviceName(props.device) }),
    target: { icon: "laptop", name: deviceName(props.device) },
    body: t("sharing.removeBody"),
    action: t("sharing.remove"),
    destructive: true,
  }, () => refreshed(removeDevice(props.envId, props.device.id)));
  const aim = useAim<AccessLevel>(() => props.device);
  const choose = (level: AccessLevel) => {
    const choices = props.choices;
    if (!choices) return;
    const presets: Record<AccessLevel, PairingScope[] | undefined> = { standard: choices.standard, readOnly: choices.readOnly, custom: undefined };
    const scopes = presets[level];
    if (!scopes) return customizing.set(true);
    aim.at(level);
    void reportAsync(refreshed(setDeviceAccess(props.envId, props.device.id, scopes)).then((result) => {
      if (!result.ok) aim.miss();
      return result;
    }));
  };
  return (
    <Row
      entry={settingText("sharing.clients", { scope: props.device.id, label: deviceName(props.device) })}
      title={props.device.current ? t("sharing.thisDevice", { name: deviceName(props.device) }) : deviceName(props.device)}
      description={joinDots([
        props.device.account ? t("sharing.source.account") : t("sharing.source.direct"),
        live() ? t("sharing.connected") : t("sharing.lastSeen", { when: moment(props.device.lastSeenAt, "auto") }),
      ])}
      leading={<Glyph kind={live() ? "success" : "idle"} />}
      testID={`sharing-client-${props.device.id}`}
      body={explained() ? (
        <View class="gap-2">
          <Txt size="small" tone="3" tabular>{addedOn(props.device)}</Txt>
          <GrantedScopes scopes={props.device.scopes} testID={`sharing-client-scopes-${props.device.id}`} />
        </View>
      ) : undefined}
    >
      <If when={adjustable()} else={
        <>
          <Txt size="small" tone="3">{accessNames[props.device.access]()}</Txt>
          <RowEnd><IconButton icon="chevron-right" label={t("sharing.deviceInfo", { name: deviceName(props.device) })}
            testID={`sharing-client-details-${props.device.id}`} turned={details.open()} onPress={details.toggle} /></RowEnd>
        </>
      }>
        <Select testID={`sharing-client-level-${props.device.id}`} label={t("sharing.levelOf", { name: deviceName(props.device) })}
          value={aim.value() ?? props.device.access} busy={aim.value() !== null} options={levels.map((level) => ({ value: level, label: accessNames[level](), opens: level === "custom" }))} onChange={choose} />
      </If>
      <If when={props.manage && !props.device.current}>
        <RowEnd><IconButton icon="trash" label={t("sharing.removeNamed", { name: deviceName(props.device) })}
          onPress={() => void remove()} testID={`sharing-client-revoke-${props.device.id}`} /></RowEnd>
      </If>
      <If when={customizing() ? props.choices : undefined}>
        {(choices) => <LevelDialog envId={props.envId} device={props.device} choices={choices()} onClose={() => customizing.set(false)} />}
      </If>
    </Row>
  );
}

const decide = (decision: Promise<ConnectHostView>) => void reportAsync(decision.then((view) => {
  refreshAccess();
  return { ok: !view.error, code: view.error };
}));

function WaitingRow(props: { envId: string; device: ConnectDeviceView }) {
  const name = () => props.device.label ?? t("connect.device.unnamed");
  const action = () => changingConnectDevice(props.envId, props.device.key);
  const busy = () => action() !== undefined;
  const code = () => props.device.verificationCode;
  return (
    <Row
      entry={settingText("connect.devices", { scope: props.device.key, label: name() })}
      title={name()}
      description={joinDots([t("connect.device.waiting"), code() ? t("connect.device.code", { code: code() ?? "" }) : ""].filter(Boolean))}
      leading={<Glyph kind="warning" />}
      testID={`connect-device-${props.device.key}`}
    >
      <Button label={t("connect.device.deny")} disabled={busy()} busy={action() === "deny"} onPress={() => decide(denyConnectDevice(props.envId, props.device.key))} testID={`connect-device-deny-${props.device.key}`} />
      <Button variant="solid" label={t("connect.device.approve")} disabled={busy()} busy={action() === "approve"} onPress={() => decide(approveConnectDevice(props.envId, props.device.key))} testID={`connect-device-approve-${props.device.key}`} />
    </Row>
  );
}

function JoinRow(props: { envId: string; host: ConnectHostView }) {
  const aim = useAim<"ask" | "open">(() => props.host);
  return (
    <SelectRow entry={rows.join} testID="sharing-join" disabled={!props.host.canChangePolicy}
      value={aim.value() ?? (props.host.requireApproval ? "ask" : "open")} busy={aim.value() !== null}
      options={[{ value: "open", label: t("connect.join.open") }, { value: "ask", label: t("connect.join.ask") }]}
      save={(choice) => {
        aim.at(choice);
        return setConnectApproval(props.envId, choice === "ask").then((view) => {
          aim.miss();
          return { ok: !view.error, code: view.error };
        });
      }} />
  );
}

export function useHostAccess(env: () => EnvironmentView) {
  const envId = () => env().envId;
  const readable = () => hasPermission(envId(), "accessRead");
  const access = resource(() => readable() && {
    envId: envId(), revision: accessRevision(), manage: env().permissions?.accessWrite,
  }, (request) => hostAccess(request.envId));
  const current = () => readable() ? access() : undefined;
  const view = bridged(current, () => restartingHere(envId()) || (readable() && !current()));
  return { view, loading: access.loading, waiting: () => access.loading() && !view() };
}

export type HostAccess = ReturnType<typeof useHostAccess>;

const removeOthers = (env: EnvironmentView) => confirmAndRun({
  title: t("sharing.removeAllTitle"),
  target: { icon: "laptop", name: machineName(env) },
  body: t("sharing.removeAllBody"),
  action: t("sharing.remove"),
  destructive: true,
}, () => refreshed(revokeOtherClients(env.envId)));

export function DeviceAccess(props: { env: EnvironmentView; access: HostAccess }) {
  const envId = () => props.env.envId;
  const local = () => envId() === LOCAL;
  const host = connectHostState(envId);
  const linked = () => {
    const view = host.view();
    return isLinked(view) ? view : null;
  };
  const joinable = () => {
    const view = host.view();
    return view && (isLinked(view) || view.canChangePolicy) ? view : null;
  };
  const waiting = () => linked()?.canManageDevices ? (linked()?.devices ?? []).filter((device) => device.state === "pending") : [];
  const canInvite = () => allows(props.env, props.env.permissions?.level ? "accessWrite" : "accessRead");
  const creating = signal<{ envId: string; choices: PairingChoices } | null>(null);
  const current = () => props.access.view();
  const manage = () => current()?.canManageDevices === true;
  const invite = () => {
    const view = current();
    if (!props.access.loading() && view?.canManageDevices && canInvite()) creating.set({ envId: envId(), choices: view.pairing });
  };
  const devices = () => current()?.devices ?? [];
  const now = linkClock(() => (current()?.links ?? []).reduce((until, link) => Math.max(until, link.expiresAt), 0));
  const links = () => (current()?.links ?? []).filter((link) => link.expiresAt > now());
  const refused = () => current()?.error;
  const denied = () => !allows(props.env, "accessRead") || !!refused();
  const fromBrowser = () => local() && !localEnvironmentAvailable() && refused() === "localOwnerRequired";
  const granted = () => (
    <If when={!denied()} else={
      <SettingRow title={fromBrowser() || !refused() ? t("machines.noAccess") : failureText(refused())}
        description={fromBrowser() ? t("sharing.manageOnHost") : t("sharing.noAccessHint")} testID="sharing-no-access" />
    }>
      <If when={props.access.waiting()}><SkeletonRows look="setting" count={2} label={rows.clients.label()} testID="sharing-clients-loading" /></If>
      <Each of={devices()} key={(device) => device.id}>
        {(device) => <DeviceRow envId={envId()} manage={manage()} device={device()} choices={current()?.pairing} />}
      </Each>
      <Each of={links()} key={(link) => link.id}>
        {(link) => <LinkRow envId={envId()} manage={manage()} link={link()} now={now()} />}
      </Each>
      <If when={canInvite() && (manage() || props.access.waiting())}>
        <Target entry={rows.create}><AddRow label={rows.create.label()} disabled={!manage()} onPress={invite} testID="sharing-create" /></Target>
      </If>
      <If when={manage() && devices().filter((device) => !device.current).length + links().length > 1}>
        <AddRow icon="trash" label={t("sharing.removeAll")} onPress={() => void removeOthers(props.env)} testID="sharing-revoke-others" />
      </If>
    </If>
  );
  const list = () => (
    <>
      <If when={joinable()}>{(view) => <JoinRow envId={envId()} host={view()} />}</If>
      <Each of={waiting()} key={(device) => device.key}>
        {(device) => <WaitingRow envId={envId()} device={device()} />}
      </Each>
      {granted()}
    </>
  );
  return (
    <If when={isOnline(envId()) && current()?.sharing !== false}>
      <Target entry={rows.clients}>
        <If when={local()} else={
          <View testID="sharing-clients"><If when={!denied()} else={list()}><SettingDisclosure title={t("sharing.clientsOn", { name: machineName(props.env) })} testID="sharing-devices"
            targeted={[rows.clients.id, rows.create.id, rows.join.id].includes(targetRow() ?? "") || waiting().length > 0}
            dense={false} status={<If when={waiting().length > 0} else={<Txt size="small" tone="3" lines={1}>{current() ? tn("sharing.devices", devices().length) : ""}</Txt>}>
              <Glyph kind="warning" /><Txt size="small" tone="2" lines={1}>{t("sharing.waiting", { count: waiting().length })}</Txt>
            </If>}>
            {list()}
          </SettingDisclosure></If></View>
        }>
          <SettingGroup label={rows.clients.label()} testID="sharing-clients">
            {list()}
          </SettingGroup>
        </If>
      </Target>
      <If when={creating()?.envId === envId() && canInvite() ? creating() : null}>
        {(target) => <CreateLinkDialog envId={target().envId} name={machineName(props.env)} choices={target().choices} refresh={refreshAccess} onClose={() => creating.set(null)} />}
      </If>
    </If>
  );
}
