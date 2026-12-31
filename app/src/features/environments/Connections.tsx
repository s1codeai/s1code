import { computed, signal, untracked, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { joinDots } from "../../i18n/format";
import { sustained, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { confirmAndRun } from "../../shared/confirm";
import { connectConfigured } from "../../shared/connectConfig";
import { copyText, reportAsync } from "../../shared/feedback";
import { machineName } from "../../shared/names";
import { checkEnvironmentRoutes, placeForRoute, setNetworkAccess, setTailscaleServe } from "../../store/environments";
import { allows, environmentOf, hasPermission, LOCAL, localOnline } from "../../store/session";
import type { EnvironmentView, HostAccessView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Glyph } from "../../ui/Glyph";
import { isNarrow } from "../../ui/layout";
import type { IconName } from "../../ui/icons";
import { ChoiceItem, ContextMenu, Menu, MenuIconTrigger, MenuItem, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { SettingGroup } from "../../ui/Setting";
import { Sortable } from "../../ui/Sortable";
import { StatusLine, warningStatus } from "../../ui/Status";
import { classes, flatNote, flatRow, rowGroup, rowHover } from "../../ui/styles";
import { Switch } from "../../ui/Switch";
import { Txt } from "../../ui/Txt";
import { SkeletonRows } from "../../ui/Skeleton";
import { duringRestart } from "../settings/daemon";
import { settingText, type SettingEntry, Target } from "../settings/rows";
import { refreshAccess } from "./accessRevision";
import { openAddWay, openSignInAgain, orderWays, preferWay, removeWay, sshAvailable, stopWays } from "./actions";
import { type ConnectHostState, connectHostState } from "./connectHost";
import { localEnvironmentAvailable } from "./LocalEnvironment";
import { routeNetworkName, wayName } from "./presentation";
import { isOnly, isStopped, leadOf, removable, switching, type Way, type WayKind, waysOf, withComing } from "./ways";
import { connectSwitch, inTailnet, type Line, tailnetEndpoint, tailnetSwitch, useAim, wayLine, type WaySwitch } from "./waySwitches";

const names = ["ways.title", "ways.titleHere"];

const rows = {
  ssh: settingText("route.ssh", { aliases: names, keywords: ["server", "password", "key"] }),
  tailnet: settingText("route.tailnet", { aliases: [...names, "sharing.tailscale"], keywords: ["tailscale", "https", "serve", "private"] }),
  connect: settingText("connect.title", { aliases: names, keywords: ["relay", "tunnel", "cloudflare"] }),
  network: settingText("route.lan", { envId: LOCAL, aliases: names, keywords: ["lan", "network access", "局域网访问", "address", "bind"] }),
  add: settingText("ways.add", { aliases: [...names, "route.ssh", "route.tailnet", "connect.title", "add.way.link"] }),
};

export const networkRow = rows.network;

const entries: Record<WayKind, SettingEntry> = {
  connect: rows.connect, tailnet: rows.tailnet, ssh: rows.ssh, lan: rows.network, vpn: rows.network, public: rows.network, loopback: rows.network,
};

export function connectionRows(envId: string): SettingEntry[] {
  if (envId === LOCAL) {
    return [
      ...(localEnvironmentAvailable() ? [rows.tailnet] : []),
      ...(hasPermission(LOCAL, "relayRead") ? [rows.connect] : []),
      ...(localEnvironmentAvailable() && localOnline() ? [rows.network] : []),
    ];
  }
  const kinds = new Set(waysOf(environmentOf(envId)?.routes ?? []).map((way) => way.kind));
  return [...(["ssh", "tailnet", "connect"] as const).filter((kind) => kinds.has(kind)).map((kind) => entries[kind]), rows.add];
}

const FIRST_CHECKS = 8;
const FIRST_PACE = 4_000;
const PACE = 20_000;
const SWITCHING = 300;

const address = (origin: string) => origin.replace(/^[a-z]+:\/\//, "");

function WayRow(props: { entry: SettingEntry; title: string; line: Line; testID: string; menu?: () => JSX.Element; end?: JSX.Element; children?: JSX.Element }) {
  const open = signal(false);
  const items = () => <If when={props.menu}>{(menu) => menu()()}</If>;
  const row = () => (
    <Target entry={props.entry} testID={props.testID} class={classes(flatRow, isNarrow() ? "min-h-11 py-1.5" : "min-h-9")}>
      <Glyph kind={props.line.glyph} testID={`${props.testID}-${props.line.glyph}`} />
      <View class="min-w-0 flex-1 flex-row items-center gap-x-2" classList={{ "flex-wrap": isNarrow() }}>
        <Txt lines={1} shrink>{props.title}</Txt>
        <View class="min-w-0 shrink" classList={{ "flex-1": !isNarrow() }}>
          <StatusLine status={props.line.loud ? warningStatus(props.line.text) : null} hint={props.line.text} multiline={isNarrow()} />
        </View>
      </View>
      {props.children}
      <If when={props.menu}>
        <View class="shrink-0 transition-opacity duration-100 ease-out"
          classList={{ "opacity-0 group-hover:opacity-100 group-focus-within:opacity-100": !open() && !isNarrow() }}>
          <Menu label={t("remote.route.menu")} align="end" onOpenChange={open.set}
            trigger={<MenuIconTrigger icon="more" variant="row" label={t("remote.route.menu")} testID={`${props.testID}-menu`} />}>
            {items()}
          </Menu>
        </View>
      </If>
      {props.end}
    </Target>
  );
  return <ContextMenu disabled={!props.menu} trigger={row()}>{items()}</ContextMenu>;
}

const canTurnOff = (control: WaySwitch | undefined) => control?.canSet() === true && control.on() && !control.busy();

function WayMenu(props: { env: EnvironmentView; way: Way; ways: Way[]; testID: string; control?: WaySwitch }) {
  const known = () => props.ways.filter((way) => way.routes.length);
  const others = () => known().filter((way) => way.key !== props.way.key);
  const stopped = () => known().filter(isStopped);
  const shown = untracked(() => {
    const only = isOnly(props.env, props.way);
    const saved = !only && props.way.routes.length > 0;
    const off = isStopped(props.way);
    const alone = !off && others().every(isStopped);
    return {
      first: saved && !off && props.ways[0]?.key !== props.way.key,
      only: saved && !alone, auto: saved && alone, resume: saved && off, stop: saved && !off && !alone,
      address: props.way.kind === "connect" ? undefined : leadOf(props.way)?.origin,
      turnOff: canTurnOff(props.control) && !only,
      remove: removable(props.env, props.way),
      giveUp: props.control?.giveUp?.(),
    };
  });
  const id = (name: string) => `${props.testID}-${name}`;
  return (
    <>
      <If when={shown.first}><MenuItem icon="arrow-up" label={t("ways.useFirst")} onSelect={() => preferWay(props.env, props.way)} testID={id("first")} /></If>
      <If when={shown.only}><MenuItem icon="check-circle" label={t("ways.only")} description={t("ways.onlyHint")} onSelect={() => stopWays(props.env, others())} testID={id("only")} /></If>
      <If when={shown.auto}><MenuItem icon="refresh" label={t("ways.auto")} description={t("ways.autoHint")} onSelect={() => stopWays(props.env, [])} testID={id("auto")} /></If>
      <If when={shown.address}>
        {(origin) => <MenuItem icon="copy" label={t("remote.route.copy")} description={address(origin())} onSelect={() => copyText(origin(), "address")} testID={id("copy")} />}
      </If>
      <MenuSeparator />
      <If when={shown.resume}>
        <MenuItem icon="play" label={t("ways.resume")} onSelect={() => stopWays(props.env, stopped().filter((way) => way.key !== props.way.key))} testID={id("resume")} />
      </If>
      <If when={shown.stop}>
        <MenuItem icon="pause" label={t("ways.stop")} description={t("ways.stopHint")} onSelect={() => stopWays(props.env, [...stopped(), props.way])} testID={id("stop")} />
      </If>
      <If when={shown.turnOff}>
        <MenuItem icon="turn-off" label={t("ways.turnOffWay", { way: wayName(props.way.kind) })} asks description={t("ways.turnOffHint")}
          onSelect={() => void props.control?.set(false)} testID={id("off")} />
      </If>
      <If when={shown.giveUp}>
        {(giveUp) => <MenuItem icon="close" label={t("ways.giveUp")} onSelect={() => giveUp()()} testID={id("give-up")} />}
      </If>
      <If when={shown.remove}>
        <MenuItem icon="trash" label={t("ways.remove")} asks destructive onSelect={() => void removeWay(props.env, props.way)} testID={id("remove")} />
      </If>
    </>
  );
}

const wayMarks = { connect: "cloud", tailnet: "shield", ssh: "terminal", link: "link" } as const satisfies Record<string, IconName>;

function WayButtons(props: { control?: WaySwitch }) {
  return (
    <If when={props.control?.button()}>
      {(button) => <Button size="small" variant="outline" label={button().label()} busy={button().busy?.()} disabled={button().busy?.()} onPress={() => button().run()} testID={button().testID} />}
    </If>
  );
}

function AddWayMenu(props: { env: EnvironmentView; connect: WaySwitch; tailnet: WaySwitch }) {
  const offers = () => [
    { control: props.connect, kind: "connect" as const },
    { control: props.tailnet, kind: "tailnet" as const },
  ].flatMap(({ control, kind }) => {
    const offer = control.offer();
    return offer ? [{ ...offer, control, kind }] : [];
  });
  return (
    <Target entry={rows.add} testID="ways-add-row" class="shrink-0">
      <Menu label={t("ways.add")} align="start" trigger={<MenuTrigger variant="add" icon="plus" label={t("ways.add")} testID="ways-add" />}>
        <Each of={offers()} key={(offer) => offer.kind}>
          {(offer) => (
            <ChoiceItem icon={wayMarks[offer().kind]} label={wayName(offer().kind)} description={offer().hint} disabled={offer().blocked} onSelect={() => void offer().control.set(true)} testID={`ways-add-${offer().kind}`} />
          )}
        </Each>
        <If when={sshAvailable()}>
          <ChoiceItem icon={wayMarks.ssh} label={wayName("ssh")} description={t("ways.sshHint")} onSelect={() => openAddWay(props.env.envId, "ssh")} testID="ways-add-ssh" />
        </If>
        <ChoiceItem icon={wayMarks.link} label={t("add.way.link")} description={t("ways.linkHint")} onSelect={() => openAddWay(props.env.envId, "link")} testID="ways-add-link" />
      </Menu>
    </Target>
  );
}

function RemoteWays(props: { env: EnvironmentView; access: HostAccessView | undefined; host: ConnectHostState }) {
  const connect = connectSwitch(() => props.env, props.host);
  const tailnet = tailnetSwitch(() => props.env, () => props.access);
  const switches: Partial<Record<WayKind, WaySwitch>> = { connect, tailnet };
  const ways = computed(() => {
    const { envId, routes } = props.env;
    const known = waysOf(routes).filter((way) => switches[way.kind]?.listed() !== false);
    const coming = ([["tailnet", "tailnet"], ["connect", "public"]] as const)
      .filter(([kind]) => switches[kind]?.listed() && !known.some((way) => way.kind === kind))
      .map(([kind, network]) => ({ kind, place: placeForRoute(envId, network, kind === "connect") }));
    return withComing(known, routes, coming);
  });
  const moving = sustained(() => props.env.routes.some((route) => route.switching), SWITCHING);
  const line = (way: Way): Line => moving() && switching(way)
    ? { glyph: "spin", text: t("ways.switching") }
    : switches[way.kind]?.line() ?? wayLine(props.env, way);
  const same = (way: Way) => ways().filter((other) => other.kind === way.kind);
  const title = (way: Way) => {
    const lead = leadOf(way);
    const name = lead ? routeNetworkName(lead) : wayName(way.kind);
    const twins = same(way).filter((other) => leadOf(other)?.carrier === lead?.carrier);
    return lead && twins.length > 1 ? joinDots([name, address(lead.origin)]) : name;
  };
  const testID = (way: Way) => {
    const index = same(way).findIndex((other) => other.key === way.key);
    return index > 0 ? `way-${way.kind}-${index}` : `way-${way.kind}`;
  };
  const again = (way: Way) => {
    const route = leadOf(way);
    return way.kind === "ssh" && route && !route.inUse && (route.signInRefused || route.lastOutcome?.cause?.startsWith("ssh")) ? route : undefined;
  };
  return (
    <>
      <Sortable items={ways()} keyOf={(way) => way.key} nameOf={title} fixed={(way) => way.routes.length === 0} hint={t("ways.hint")} testID="ways"
        onOrder={(keys) => orderWays(props.env, keys)}>
        {(way, grip) => {
          const control = () => switches[way().kind];
          const menu = () => (
            <WayMenu env={props.env} way={way()} ways={ways()} testID={testID(way())} control={control()} />
          );
          return (
            <WayRow entry={entries[way().kind]} title={title(way())} line={line(way())} testID={testID(way())} end={grip()}
              menu={way().routes.length || canTurnOff(control()) || control()?.giveUp?.() ? menu : undefined}>
              <WayButtons control={control()} />
              <If when={again(way())}>
                {(route) => (
                  <Button size="small" variant="outline" label={t("ways.signIn")} testID={`${testID(way())}-again`}
                    onPress={() => openSignInAgain(props.env.envId, { way: "ssh", host: route().origin })} />
                )}
              </If>
            </WayRow>
          );
        }}
      </Sortable>
      <View class="flex-row items-center justify-between gap-x-4 px-3 py-1" classList={{ "flex-wrap": isNarrow() }}>
        <AddWayMenu env={props.env} connect={connect} tailnet={tailnet} />
        <If when={ways().filter((way) => way.routes.length).length > 1}><Txt size="small" tone="4">{ways().filter((way) => way.routes.length && !isStopped(way)).length > 1 ? t("ways.hint") : t("ways.hintOnly")}</Txt></If>
      </View>
    </>
  );
}

function HereRow(props: { entry: SettingEntry; title: string; line: Line; testID: string; menu?: () => JSX.Element; end?: JSX.Element; children?: JSX.Element }) {
  return <View class={classes(rowGroup, rowHover)}><WayRow {...props} /></View>;
}

function HereWays(props: { env: EnvironmentView; access: HostAccessView | undefined; host: ConnectHostState; shows: { connect: boolean; tailnet: boolean } }) {
  const connect = connectSwitch(() => props.env, props.host);
  const tailnet = tailnetSwitch(() => props.env, () => props.access);
  const endpoint = () => tailnetEndpoint(props.access);
  const served = () => props.access?.endpoints.some((entry) => inTailnet(entry) && entry.origin.startsWith("https://")) === true;
  const serve = (next: boolean) => reportAsync(setTailscaleServe(props.env.envId, next).then((result) => {
    refreshAccess();
    return result;
  }));
  return (
    <>
      <If when={props.shows.connect}>
        <HereRow entry={rows.connect} title={rows.connect.label()} line={connect.line()} testID="way-connect"
          end={
            <If when={props.host.view() && !props.host.view()?.error}>
              <Switch testID="sharing-connect-switch" label={rows.connect.label()} checked={connect.on()} busy={connect.busy()} disabled={!connect.canSet()} onChange={(on) => void connect.set(on)} />
            </If>
          }>
          <WayButtons control={connect} />
        </HereRow>
      </If>
      <If when={props.shows.tailnet}>
        <HereRow entry={rows.tailnet} title={rows.tailnet.label()} line={tailnet.line()} testID="way-tailnet"
          menu={endpoint() || props.access?.canConfigureServe ? () => (
            <>
              <If when={endpoint()}>
                {(entry) => <MenuItem icon="copy" label={t("remote.route.copy")} description={address(entry().origin)} onSelect={() => copyText(entry().origin, "address")} testID="way-tailnet-copy" />}
              </If>
              <If when={props.access?.canConfigureServe}>
                <MenuItem icon="shield" on={served()} label={t("sharing.tailscale")} description={t("sharing.tailscaleHint")} onSelect={() => void serve(!served())} testID="sharing-tailscale" />
              </If>
            </>
          ) : undefined}
          end={
            <If when={tailnet.canSet()}>
              <Switch testID="sharing-tailnet-direct" label={rows.tailnet.label()} checked={tailnet.on()} busy={tailnet.busy()} onChange={(on) => void tailnet.set(on)} />
            </If>
          } />
      </If>
      <If when={!props.access?.error ? props.access : undefined}>{(access) => <NetworkRow env={props.env} access={access()} />}</If>
    </>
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
    <HereRow entry={rows.network} title={rows.network.label()} line={line()} testID="way-lan"
      menu={endpoint() ? () => (
        <If when={endpoint()}>
          {(entry) => <MenuItem icon="copy" label={t("remote.route.copy")} description={address(entry().origin)} onSelect={() => copyText(entry().origin, "address")} testID="way-lan-copy" />}
        </If>
      ) : undefined}
      end={
        <Switch testID="sharing-network" label={rows.network.label()} checked={aim.value() ?? network().enabled} busy={aim.value() !== null}
          disabled={network().locked} onChange={(on) => void change(on)} />
      } />
  );
}

function useRouteChecks(env: () => EnvironmentView) {
  const timer = pending();
  const checked = computed(() => env().envId !== LOCAL && env().connection === "online" && env().routes.length > 1
    ? JSON.stringify([env().envId, ...env().routes.map((route) => route.id).sort()]) : null);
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

export function Connections(props: { env: EnvironmentView; access: HostAccessView | undefined; waiting: boolean }) {
  const local = () => props.env.envId === LOCAL;
  const host = connectHostState(() => props.env.envId);
  const connect = () => connectConfigured() && (allows(props.env, "relayRead") || props.env.routes.some((route) => route.connect));
  const network = () => local() && !props.access?.error && !!props.access;
  useRouteChecks(() => props.env);
  return (
    <If when={!local() || (props.access?.sharing !== false && (connect() || network() || props.waiting))}>
      <View testID={`env-ways-${props.env.envId}`}>
        <SettingGroup flat label={local() ? t("ways.titleHere") : t("ways.title")} testID="sharing-machine">
          <If when={local()} else={<RemoteWays env={props.env} access={props.access} host={host} />}>
            <HereWays env={props.env} access={props.access} host={host} shows={{ connect: connect(), tailnet: props.access?.canConfigureServe === true }} />
            <If when={props.waiting}><SkeletonRows look="setting" count={connect() ? 1 : 2} label={t("ways.titleHere")} testID="ways-loading" /></If>
          </If>
        </SettingGroup>
        <If when={local()}><View class={flatNote}><Txt size="small" tone="4">{t("ways.hintHere")}</Txt></View></If>
      </View>
    </If>
  );
}
