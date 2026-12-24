import { computed, signal, untracked, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { joinDots } from "../../i18n/format";
import { sustained, task, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { failureDetail, isUnlinked, networkNames } from "../../shared/connection";
import { confirmAndRun, confirmIf } from "../../shared/confirm";
import { connectConfigured } from "../../shared/connectConfig";
import { copyText, reportAsync } from "../../shared/feedback";
import { failureText } from "../../shared/failures";
import { machineName } from "../../shared/names";
import { connectEnvironment, retryConnectHost, setConnectApproval } from "../../store/connect";
import { checkEnvironmentRoutes, setNetworkAccess, setTailnetAccess, setTailscaleServe } from "../../store/environments";
import { allows, hasPermission, LOCAL, localOnline } from "../../store/session";
import type { ConnectTunnelState, EnvironmentView, HostAccessView, RouteNetwork, RouteView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Glyph, type GlyphKind } from "../../ui/Glyph";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { SettingGroup } from "../../ui/Setting";
import { warningStatus } from "../../ui/Status";
import { Switch } from "../../ui/Switch";
import { Txt } from "../../ui/Txt";
import { duringRestart } from "../settings/daemon";
import { Row, settingText, type SettingEntry } from "../settings/rows";
import { refreshAccess } from "./accessRevision";
import { openAddWay, openSignInAgain, ownDeviceName, preferRoute, removeRoute, sshAvailable, withoutRoute } from "./actions";
import { signIn } from "./accountState";
import { refreshAccountMachines } from "./accountMachines";
import { type ConnectHostState, connectHostState, linkSwitch } from "./connectHost";
import { localEnvironmentAvailable } from "./LocalEnvironment";

const rows = {
  ssh: settingText("route.ssh", { aliases: ["ways.title"], keywords: ["server", "password", "key"] }),
  tailnet: settingText("route.tailnet", { aliases: ["ways.title", "sharing.tailscale"], keywords: ["tailscale", "https", "serve", "private"] }),
  connect: settingText("connect.title", { aliases: ["ways.title", "connect.requireApproval"], keywords: ["relay", "tunnel", "cloudflare"] }),
  network: settingText("route.lan", { envId: LOCAL, aliases: ["ways.title"], keywords: ["lan", "network access", "局域网访问", "address", "bind"] }),
};

export const networkRow = rows.network;

export const connectionRows = (envId: string): SettingEntry[] => [
  ...(envId !== LOCAL && sshAvailable() ? [rows.ssh] : []),
  ...(envId !== LOCAL || localEnvironmentAvailable() ? [rows.tailnet] : []),
  ...(hasPermission(envId, "relayRead") ? [rows.connect] : []),
  ...(localEnvironmentAvailable() && localOnline() ? [rows.network] : []),
];

type Line = { glyph: GlyphKind; text: string; loud?: boolean };

const FIRST_CHECKS = 8;
const FIRST_PACE = 4_000;
const PACE = 20_000;
const SETTLE = 60_000;
const UNUSED = 20_000;
const spare: RouteNetwork[] = ["lan", "vpn", "public", "loopback"];

const isOnly = (env: EnvironmentView, route: RouteView | undefined) => !!route && env.routes.every((entry) => entry.id === route.id);

function routeLine(env: EnvironmentView, route: RouteView): Line {
  if (!env.enabled) return { glyph: "idle", text: t("env.status.off") };
  if (route.inUse) return { glyph: "success", text: isOnly(env, route) ? t("ways.onlyOne") : t("ways.inUse") };
  if (route.signInRefused) return { glyph: "warning", text: t("ways.refused"), loud: true };
  const cause = route.lastOutcome?.cause;
  if (cause) return { glyph: "warning", text: t("ways.down", { reason: failureDetail(cause) }) };
  return env.connection === "online" ? { glyph: "ring", text: t("ways.ready") } : { glyph: "idle", text: t("ways.untried") };
}

function useSettling() {
  const active = signal(false);
  const timer = pending();
  return {
    begin: () => {
      active.set(true);
      timer.after(SETTLE, () => active.set(false));
    },
    soften: (line: Line): Line => active() && line.glyph === "warning" && !line.loud ? { glyph: "spin", text: t("ways.finding") } : line,
  };
}

function WayRow(props: { entry: SettingEntry; title?: string; line: Line; testID: string; children?: JSX.Element }) {
  return (
    <Row entry={props.entry} title={props.title} testID={props.testID} leading={<Glyph kind={props.line.glyph} testID={`${props.testID}-${props.line.glyph}`} />}
      description={props.line.text} status={props.line.loud ? warningStatus(props.line.text) : null}>
      {props.children}
    </Row>
  );
}

function RouteMenu(props: { env: EnvironmentView; route?: RouteView; testID: string; children?: JSX.Element }) {
  return (
    <Menu label={t("remote.route.menu")} align="end"
      trigger={<MenuIconTrigger icon="more" label={t("remote.route.menu")} testID={`${props.testID}-menu`} />}>
      <If when={props.route}>
        {(route) => (
          <>
            <MenuItem checkable label={t("ways.useFirst")} checked={props.env.routes[0]?.id === route().id} disabled={props.env.routes.length < 2}
              onSelect={() => preferRoute(props.env, route())} testID={`${props.testID}-first`} />
            <MenuItem icon="copy" label={t("remote.route.copy")} onSelect={() => copyText(route().origin, "address")} testID={`${props.testID}-copy`} />
          </>
        )}
      </If>
      {props.children}
      <If when={props.route}>
        {(route) => (
          <>
            <MenuSeparator />
            <MenuItem icon="trash" label={t("ways.remove")} disabled={route().learned || isOnly(props.env, route())}
              description={route().learned ? t("remote.route.learnedHint") : undefined}
              onSelect={() => void removeRoute(props.env, route())} testID={`${props.testID}-remove`} />
          </>
        )}
      </If>
    </Menu>
  );
}

const confirmOff = async (env: EnvironmentView, way: string, route: RouteView | undefined) => !route?.inUse || confirmIf(true, {
  title: t("ways.turnOffTitle", { way }),
  target: { icon: "cloud", name: machineName(env) },
  ...withoutRoute(env, route),
  action: t("machines.turnOff"),
});

function useAim(access: () => HostAccessView | undefined) {
  const aim = signal<boolean | null>(null);
  let before: HostAccessView | undefined;
  watch(computed(access), (view) => { if (view && view !== before) aim.set(null); });
  return {
    value: () => aim(),
    at: (next: boolean) => {
      before = untracked(access);
      aim.set(next);
    },
    miss: () => aim.set(null),
  };
}

const inTailnet = (entry: { network: RouteNetwork }) => entry.network === "tailnet" || entry.network === "vpn";

function SshRows(props: { env: EnvironmentView }) {
  const routes = () => props.env.routes.filter((route) => route.network === "ssh" && !route.connect);
  const line = (route: RouteView) => {
    const state = routeLine(props.env, route);
    return routes().length > 1 ? { ...state, text: joinDots([route.origin.replace(/^ssh:\/\//, ""), state.text]) } : state;
  };
  const refused = (route: RouteView) => !route.inUse && (route.signInRefused || !!route.lastOutcome?.cause?.startsWith("ssh"));
  return (
    <>
      <Each of={routes()} key={(route) => route.id}>
        {(route, index) => (
          <WayRow entry={rows.ssh} line={line(route())} testID={index() ? `way-ssh-${index()}` : "way-ssh"}>
            <If when={refused(route())}>
              <Button variant="outline" label={t("ways.signIn")} testID="way-ssh-again"
                onPress={() => openSignInAgain(props.env.envId, { way: "ssh", host: route().origin })} />
            </If>
            <RouteMenu env={props.env} route={route()} testID="way-ssh" />
          </WayRow>
        )}
      </Each>
      <If when={!routes().length && sshAvailable()}>
        <WayRow entry={rows.ssh} line={{ glyph: "idle", text: t("ways.sshHint") }} testID="way-ssh">
          <Button variant="outline" label={t("ways.setUp")} onPress={() => openAddWay(props.env.envId, "ssh")} testID="way-ssh-set-up" />
        </WayRow>
      </If>
    </>
  );
}

function TailscaleRow(props: { env: EnvironmentView; access: HostAccessView | undefined }) {
  const local = () => props.env.envId === LOCAL;
  const route = () => props.env.routes.find((entry) => entry.network === "tailnet" && !entry.connect);
  const endpoint = () => props.access?.endpoints.find((entry) => inTailnet(entry) && !entry.origin.startsWith("https://"));
  const served = () => props.access?.endpoints.some((entry) => inTailnet(entry) && entry.origin.startsWith("https://")) === true;
  const aim = useAim(() => props.access);
  const settling = useSettling();
  const on = () => aim.value() ?? props.access?.tailnetAccess === true;
  const change = task(async (next: boolean) => {
    if (!next && !await confirmOff(props.env, rows.tailnet.label(), route())) return;
    aim.at(next);
    await reportAsync(setTailnetAccess(props.env.envId, next).then((result) => {
      if (!result.ok) aim.miss();
      else if (next) settling.begin();
      return result;
    }));
    refreshAccess();
  });
  const used = () => {
    const found = route();
    const off = aim.value() === false || (props.access && !on() && found?.learned && !found.inUse);
    return off ? undefined : found;
  };
  const serve = (next: boolean) => reportAsync(setTailscaleServe(props.env.envId, next).then((result) => {
    refreshAccess();
    return result;
  }));
  const missing = () => local() ? t("ways.tailnetMissingHere") : t("ways.tailnetMissing");
  const line = (): Line => {
    if (aim.value() === true) return { glyph: "spin", text: t("ways.turningOn") };
    if (aim.value() === false && change.busy()) return { glyph: "spin", text: t("ways.turningOff") };
    const found = used();
    if (found) return settling.soften(routeLine(props.env, found));
    if (!props.access) return { glyph: "idle", text: t("ways.tailnetHint") };
    if (props.access.tailnetAccess == null) return { glyph: "idle", text: missing() };
    if (!on()) return { glyph: "idle", text: t("ways.tailnetHint") };
    if (!endpoint()) return { glyph: "warning", text: missing() };
    if (local()) return { glyph: "success", text: t("ways.tailnetOn") };
    return { glyph: "spin", text: t("ways.finding") };
  };
  return (
    <WayRow entry={rows.tailnet} line={line()} testID="way-tailnet">
      <If when={route() || (local() && (endpoint() || props.access?.canConfigureServe))}>
        <RouteMenu env={props.env} route={route()} testID="way-tailnet">
          <If when={local() ? endpoint() : undefined}>
            {(entry) => <MenuItem icon="copy" label={t("remote.route.copy")} onSelect={() => copyText(entry().origin, "address")} testID="way-tailnet-copy" />}
          </If>
          <If when={local() && props.access?.canConfigureServe}>
            <MenuItem checkable="multiple" checked={served()} label={t("sharing.tailscale")} description={t("sharing.tailscaleHint")}
              onSelect={() => void serve(!served())} testID="sharing-tailscale" />
          </If>
        </RouteMenu>
      </If>
      <If when={props.access?.tailnetAccess != null}>
        <Switch testID="sharing-tailnet-direct" label={rows.tailnet.label()} checked={on()}
          busy={change.busy()} disabled={on() && isOnly(props.env, route())} onChange={(next) => void change(next)} />
      </If>
    </WayRow>
  );
}

const troubled = new Set<ConnectTunnelState | null | undefined>(["recovering", "unavailable"]);

function ConnectRow(props: { env: EnvironmentView; host: ConnectHostState }) {
  const local = () => props.env.envId === LOCAL;
  const view = () => props.host.view();
  const route = () => props.env.routes.find((entry) => entry.connect);
  const link = linkSwitch(() => props.env.envId, props.host);
  const missing = () => !local() && link.linked() && !route() && props.env.enabled;
  const unused = sustained(missing, UNUSED);
  const settling = useSettling();
  const using = task(async () => {
    if (!await link.signInFirst()) return;
    await reportAsync(connectEnvironment(props.env.envId, ownDeviceName()));
    refreshAccountMachines();
  });
  const refused = () => {
    const code = view()?.error;
    return code && code !== "localOwnerRequired" && code !== "insufficientScope" && code !== "unknownOp" ? code : undefined;
  };
  const approval = (required: boolean) => void props.host.apply(setConnectApproval(props.env.envId, required));
  const toggle = async (on: boolean) => {
    if (!on && !await confirmOff(props.env, rows.connect.label(), route())) return;
    await link.toggle(on);
    if (on) settling.begin();
  };
  const idle = () => {
    if (local()) return t("connect.host.off");
    return view()?.canLink === false ? t("ways.connectThere") : t("ways.connectHint");
  };
  const line = (): Line => {
    const problem = link.problem();
    if (problem) return { glyph: "warning", text: problem, loud: true };
    if (signIn.busy() && link.toggle.busy()) return { glyph: "spin", text: t("ways.signingIn") };
    if (link.toggle.busy()) return { glyph: "spin", text: link.checked() ? t("ways.turningOn") : t("ways.turningOff") };
    const code = refused();
    if (code) return { glyph: "warning", text: failureText(code), loud: true };
    if (view()?.relayChanged) return { glyph: "warning", text: t("connect.relayChanged"), loud: true };
    const known = link.off() ? undefined : route();
    if (link.starting() && !known?.inUse) return { glyph: "spin", text: t("ways.starting") };
    if (isUnlinked(props.env)) return { glyph: "warning", text: failureDetail("notLinked"), loud: true };
    if (known) return settling.soften(routeLine(props.env, known));
    if (!link.linked()) return { glyph: "idle", text: idle() };
    if (troubled.has(view()?.tunnel)) return { glyph: "warning", text: t("connect.host.unreachable") };
    if (local()) return { glyph: "success", text: t("connect.host.reachable") };
    return unused() ? { glyph: "idle", text: t("ways.connectUnused") } : { glyph: "spin", text: t("ways.finding") };
  };
  return (
    <WayRow entry={rows.connect} line={line()} testID="way-connect">
      <If when={refused()}>
        <Button variant="outline" label={t("remote.retry")} onPress={() => retryConnectHost(props.env.envId)} testID="sharing-connect-retry" />
      </If>
      <If when={unused() && link.linked()}>
        <Button variant="outline" label={t("ways.use")} busy={using.busy()} disabled={using.busy()} onPress={() => void using()} testID="way-connect-use" />
      </If>
      <If when={route() || view()?.canChangePolicy}>
        <RouteMenu env={props.env} route={route()} testID="way-connect">
          <If when={view()?.canChangePolicy}>
            <MenuItem checkable="multiple" checked={view()?.requireApproval === true} label={t("connect.requireApproval")} description={t("connect.requireApprovalHint")}
              onSelect={() => approval(view()?.requireApproval !== true)} testID="sharing-connect-approval" />
          </If>
        </RouteMenu>
      </If>
      <If when={view() && !view()?.error}>
        <Switch testID="sharing-connect-switch" label={rows.connect.label()} checked={link.checked()}
          busy={link.toggle.busy()} disabled={link.disabled() || (link.checked() && isOnly(props.env, route()))} onChange={(on) => void toggle(on)} />
      </If>
    </WayRow>
  );
}

function SpareRows(props: { env: EnvironmentView }) {
  const routes = () => props.env.routes.filter((route) => !route.connect && spare.includes(route.network));
  return (
    <Each of={routes()} key={(route) => route.id}>
      {(route) => (
        <WayRow entry={rows.network} title={networkNames[route().network]()} line={routeLine(props.env, route())} testID={`way-${route().network}`}>
          <RouteMenu env={props.env} route={route()} testID={`way-${route().network}`} />
        </WayRow>
      )}
    </Each>
  );
}

function NetworkRow(props: { env: EnvironmentView; access: HostAccessView }) {
  const network = () => props.access.networkAccess;
  const endpoint = () => props.access.endpoints.find((entry) => entry.network === "lan");
  const aim = useAim(() => props.access);
  const line = (): Line => {
    if (aim.value() !== null) return { glyph: "spin", text: t("settings.env.restarting") };
    if (network().locked) return { glyph: network().enabled ? "success" : "idle", text: t("sharing.networkLocked") };
    return network().enabled ? { glyph: "success", text: t("ways.networkOn") } : { glyph: "idle", text: t("sharing.networkHint") };
  };
  const change = (enabled: boolean) => confirmAndRun({
    title: enabled ? t("sharing.networkOnTitle") : t("sharing.networkOffTitle"),
    target: { icon: "laptop", name: machineName(props.env) },
    body: enabled ? t("sharing.networkOnBody") : t("sharing.networkOffBody"),
    action: enabled ? t("sharing.networkOn") : t("sharing.networkOff"),
  }, () => {
    aim.at(enabled);
    return duringRestart(setNetworkAccess(props.env.envId, enabled)).then((result) => {
      if (!result.ok) aim.miss();
      return result;
    });
  });
  return (
    <WayRow entry={rows.network} line={line()} testID="way-lan">
      <If when={endpoint()}>
        {(entry) => (
          <RouteMenu env={props.env} testID="way-lan">
            <MenuItem icon="copy" label={t("remote.route.copy")} onSelect={() => copyText(entry().origin, "address")} testID="way-lan-copy" />
          </RouteMenu>
        )}
      </If>
      <Switch testID="sharing-network" label={rows.network.label()} checked={aim.value() ?? network().enabled} busy={aim.value() !== null}
        disabled={network().locked} onChange={(on) => void change(on)} />
    </WayRow>
  );
}

function useRouteChecks(env: () => EnvironmentView) {
  const timer = pending();
  const checked = computed(() => env().envId !== LOCAL && env().connection === "online" && env().routes.length > 1
    ? JSON.stringify([env().envId, ...env().routes.map((route) => route.id)]) : null);
  watch(checked, (key) => {
    if (!key) return;
    let done = 0;
    const check = () => {
      checkEnvironmentRoutes(env().envId);
      done += 1;
      timer.after(done < FIRST_CHECKS ? FIRST_PACE : PACE, check);
    };
    check();
    return timer.cancel;
  });
}

export function Connections(props: { env: EnvironmentView; access: HostAccessView | undefined }) {
  const local = () => props.env.envId === LOCAL;
  const host = connectHostState(() => props.env.envId);
  const online = () => props.env.connection === "online";
  const connect = () => connectConfigured() && (allows(props.env, "relayRead") || props.env.routes.some((route) => route.connect));
  const tailnet = () => local() ? props.access?.canConfigureServe : online() || props.env.routes.some((route) => route.network === "tailnet" && !route.connect);
  const network = () => local() && !props.access?.error ? props.access : undefined;
  useRouteChecks(() => props.env);
  return (
    <If when={!local() || connect() || network()}>
      <View testID={`env-ways-${props.env.envId}`}>
        <SettingGroup label={local() ? t("ways.titleHere") : t("ways.title")} testID="sharing-machine">
          <If when={!local()}><SshRows env={props.env} /></If>
          <If when={connect()}><ConnectRow env={props.env} host={host} /></If>
          <If when={tailnet()}><TailscaleRow env={props.env} access={props.access} /></If>
          <If when={!local()}><SpareRows env={props.env} /></If>
          <If when={network()}>{(access) => <NetworkRow env={props.env} access={access()} />}</If>
        </SettingGroup>
        <View class="px-3 pt-2"><Txt size="small" tone="3">{local() ? t("ways.hintHere") : t("ways.hint")}</Txt></View>
      </View>
    </If>
  );
}
