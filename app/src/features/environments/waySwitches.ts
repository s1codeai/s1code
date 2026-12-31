import { computed, signal, untracked } from "nsh";
import { t } from "nsh/i18n";
import { sustained, task, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { connectConfigured } from "../../shared/connectConfig";
import { failureDetail, isAnswer, isUnlinked } from "../../shared/connection";
import { confirmIf } from "../../shared/confirm";
import { failureText } from "../../shared/failures";
import { machineName } from "../../shared/names";
import { reportAsync } from "../../shared/feedback";
import { connectEnvironment, retryConnectHost } from "../../store/connect";
import { setTailnetAccess } from "../../store/environments";
import { LOCAL } from "../../store/session";
import type { ConnectTunnelState, EnvironmentView, HostAccessView, RouteNetwork, RouteView } from "../../store/types";
import type { GlyphKind } from "../../ui/Glyph";
import { refreshAccountMachines } from "./accountMachines";
import { signIn } from "./accountState";
import { refreshAccess } from "./accessRevision";
import { ownDeviceName, withoutWay } from "./actions";
import { type ConnectHostState, linkSwitch } from "./connectHost";
import { wayName } from "./presentation";
import { isStopped, leadOf, type Way, waysOf } from "./ways";

export type Line = { glyph: GlyphKind; text: string; loud?: boolean };

export type WayButton = { label: () => string; testID: string; busy?: () => boolean; run: () => void };

export type WaySwitch = {
  way: () => Way | undefined;
  line: () => Line;
  listed: () => boolean;
  offer: () => { hint: string; blocked: boolean } | undefined;
  on: () => boolean;
  busy: () => boolean;
  set: (on: boolean) => Promise<void>;
  canSet: () => boolean;
  button: () => WayButton | undefined;
  giveUp?: () => (() => void) | undefined;
};

const SETTLE = 60_000;
const UNUSED = 20_000;

export function wayLine(env: EnvironmentView, way: Way): Line {
  const route = leadOf(way);
  if (!route || !env.enabled) return { glyph: "idle", text: t("env.status.off") };
  if (isStopped(way)) return { glyph: "idle", text: t("ways.stopped") };
  if (route.inUse) return { glyph: "success", text: t("ways.inUse") };
  if (route.signInRefused) return { glyph: "warning", text: t("ways.refused"), loud: true };
  const cause = route.lastOutcome?.cause;
  if (cause) return { glyph: isAnswer(cause) ? "idle" : "warning", text: failureDetail(cause) };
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

const confirmOff = async (env: EnvironmentView, way: Way | undefined) => !way?.routes.some((route) => route.inUse) || confirmIf(true, {
  title: t("ways.turnOffTitle", { way: wayName(way.kind) }),
  target: { icon: "cloud", name: machineName(env) },
  ...withoutWay(env, way),
  action: t("machines.turnOff"),
});

export function useAim(access: () => HostAccessView | undefined) {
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

const wayWith = (env: EnvironmentView, own: (route: RouteView) => boolean) => waysOf(env.routes).find((way) => way.routes.some(own));

export const inTailnet = (entry: { network: RouteNetwork }) => entry.network === "tailnet" || entry.network === "vpn";
export const tailnetEndpoint = (access: HostAccessView | undefined) =>
  access?.endpoints.find((entry) => inTailnet(entry) && !entry.origin.startsWith("https://"));

export function tailnetSwitch(env: () => EnvironmentView, access: () => HostAccessView | undefined): WaySwitch {
  const local = () => env().envId === LOCAL;
  const found = () => wayWith(env(), (route) => route.network === "tailnet" && !route.connect);
  const aim = useAim(access);
  const settling = useSettling();
  const on = () => aim.value() ?? access()?.tailnetAccess === true;
  const change = task(async (next: boolean) => {
    if (!next && !await confirmOff(env(), found())) return;
    aim.at(next);
    await reportAsync(setTailnetAccess(env().envId, next).then((result) => {
      if (!result.ok) aim.miss();
      else if (next) settling.begin();
      return result;
    }));
    refreshAccess();
  });
  const gone = (way: Way) => access() && !on() && !tailnetEndpoint(access()) && way.routes.every((route) => route.learned && !route.inUse);
  const way = () => {
    const current = found();
    return !current || aim.value() === false || gone(current) ? undefined : current;
  };
  const missing = () => local() ? t("ways.tailnetMissingHere") : t("ways.tailnetMissing");
  const line = (): Line => {
    if (aim.value() === true) return { glyph: "spin", text: t("ways.turningOn") };
    if (aim.value() === false && change.busy()) return { glyph: "spin", text: t("ways.turningOff") };
    const current = way();
    if (current) return settling.soften(wayLine(env(), current));
    const view = access();
    if (!view) return { glyph: "idle", text: t("ways.tailnetHint") };
    if (view.tailnetAccess == null) return { glyph: "idle", text: missing() };
    if (!on()) return { glyph: "idle", text: t("ways.tailnetHint") };
    if (!tailnetEndpoint(view)) return { glyph: "warning", text: missing() };
    if (local()) return { glyph: "success", text: t("ways.tailnetOn") };
    return { glyph: "spin", text: t("ways.finding") };
  };
  const listed = () => !!way() || on() || change.busy();
  return {
    way, line, listed, on,
    offer: () => {
      const view = access();
      if (!view?.pairing.available.includes("relayConfigure") || listed()) return undefined;
      return view.tailnetAccess == null ? { hint: missing(), blocked: true } : { hint: t("ways.tailnetHint"), blocked: false };
    },
    busy: change.busy,
    set: change,
    canSet: () => access()?.tailnetAccess != null && (local() || !access()?.networkAccess.enabled),
    button: () => undefined,
  };
}

const troubled = new Set<ConnectTunnelState | null | undefined>(["recovering", "unavailable"]);
const quietErrors = new Set(["localOwnerRequired", "insufficientScope", "unknownOp"]);

export function connectSwitch(env: () => EnvironmentView, host: ConnectHostState): WaySwitch {
  const local = () => env().envId === LOCAL;
  const view = () => host.view();
  const found = () => wayWith(env(), (route) => route.connect);
  const link = linkSwitch(() => env().envId, host);
  const unused = sustained(() => !local() && link.linked() && !found() && env().enabled, UNUSED);
  const settling = useSettling();
  const using = task(async () => {
    if (!await link.signInFirst()) return;
    await reportAsync(connectEnvironment(env().envId, ownDeviceName()));
    refreshAccountMachines();
  });
  const refused = () => {
    const code = view()?.error;
    return code && !quietErrors.has(code) ? code : undefined;
  };
  const way = () => link.off() ? undefined : found();
  const hint = () => {
    if (local()) return t("connect.host.off");
    return view()?.canLink === false ? t("ways.connectThere") : t("ways.connectHint");
  };
  const trouble = () => {
    const problem = link.problem();
    if (problem) return problem;
    const code = refused();
    if (code) return failureText(code);
    if (view()?.relayChanged) return t("connect.relayChanged");
    return undefined;
  };
  const line = (): Line => {
    if (signIn.busy() && link.toggle.busy()) return { glyph: "spin", text: t("ways.signingIn") };
    if (link.toggle.busy()) return { glyph: "spin", text: link.checked() ? t("ways.turningOn") : t("ways.turningOff") };
    const current = way();
    const wrong = trouble();
    if (wrong) return { glyph: "warning", text: wrong, loud: true };
    if (isUnlinked(env())) return { glyph: "idle", text: failureDetail("notLinked") };
    if (link.starting() && !current?.routes.some((route) => route.inUse)) return { glyph: "spin", text: t("ways.starting") };
    if (current) return settling.soften(wayLine(env(), current));
    if (!link.linked()) return { glyph: "idle", text: hint() };
    if (troubled.has(view()?.tunnel)) return { glyph: "warning", text: t("connect.host.unreachable") };
    if (local()) return { glyph: "success", text: t("connect.host.reachable") };
    return unused() ? { glyph: "idle", text: t("ways.connectUnused") } : { glyph: "spin", text: t("ways.finding") };
  };
  const listed = () => !!way() || link.checked() || link.toggle.busy() || !!trouble() || isUnlinked(env());
  const set = async (on: boolean) => {
    if (!on && !await confirmOff(env(), found())) return;
    await link.toggle(on);
    if (on) settling.begin();
  };
  return {
    way, line, listed, set,
    on: link.checked,
    offer: () => connectConfigured() && view() && !listed() ? { hint: hint(), blocked: link.disabled() } : undefined,
    busy: link.toggle.busy,
    canSet: () => !!view() && !view()?.error && !link.disabled(),
    giveUp: () => link.problem() && !link.linked() && !way() ? link.forget : undefined,
    button: () => {
      if (refused()) return { label: () => t("ways.tryAgain"), testID: "sharing-connect-retry", run: () => retryConnectHost(env().envId) };
      if (link.problem()) return { label: () => t("ways.tryAgain"), testID: "way-connect-again", busy: link.toggle.busy, run: () => void set(true) };
      if (unused() && link.linked()) return { label: () => t("ways.use"), testID: "way-connect-use", busy: using.busy, run: () => void using() };
      return undefined;
    },
  };
}
