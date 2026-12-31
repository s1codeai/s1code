import { expect, test } from "nsh/test";
import type { RouteNetwork, RouteView } from "../../store/types";
import { leadOf, removable, routeOrder, switching, waysOf, withComing } from "./ways";
import { remote } from "../../../EnvironmentFixtures";
import type { EnvironmentView } from "../../store/types";

const route = (id: string, network: RouteNetwork, fields: Partial<RouteView> = {}): RouteView =>
  ({ id, network, origin: `https://${id}.example`, connect: false, inUse: false, switching: false, signInRefused: false, stopped: false, learned: true, ...fields });
const machine = (routes: RouteView[]): EnvironmentView => ({ ...(remote[0] as EnvironmentView), routes });

const wifi = route("wifi", "lan", { lastOutcome: { hop: "socket", cause: "timeout" } });
const cable = route("cable", "lan");
const relay = route("relay", "public", { connect: true, learned: false });
const build = route("ssh://build", "ssh", { learned: false });
const lab = route("ssh://lab", "ssh", { learned: false });

test("several addresses of one network are one way, and each server signed in to is its own", () => {
  const ways = waysOf([wifi, relay, build, cable, lab]);
  expect(ways.map((way) => [way.key, way.routes.map((entry) => entry.id)])).toEqual([
    ["lan", ["wifi", "cable"]], ["connect", ["relay"]], ["ssh://build", ["ssh://build"]], ["ssh://lab", ["ssh://lab"]],
  ]);
  expect(ways.map((way) => leadOf(way)?.id)).toEqual(["cable", "relay", "ssh://build", "ssh://lab"]);
});

test("moving a way moves all its addresses and never loses one", () => {
  expect(routeOrder([wifi, relay, build, cable], ["connect", "ssh://build", "lan"])).toEqual(["relay", "ssh://build", "wifi", "cable"]);
  expect(routeOrder([wifi, relay, cable], ["connect", "gone"])).toEqual(["relay", "wifi", "cable"]);
});

test("a way being turned on already stands where its address will be", () => {
  const routes = [wifi, build, cable, relay];
  const place = (at: number, known = waysOf(routes)) => withComing(known, routes, [{ kind: "tailnet", place: at }]).map((way) => way.key);
  expect(place(0)).toEqual(["tailnet", "lan", "ssh://build", "connect"]);
  expect(place(1)).toEqual(["lan", "tailnet", "ssh://build", "connect"]);
  expect(place(4)).toEqual(["lan", "ssh://build", "connect", "tailnet"]);
  expect(place(4, waysOf(routes).filter((way) => way.kind !== "connect"))).toEqual(["lan", "ssh://build", "tailnet"]);
});

test("only a way that does not carry the connection yet is shown as being switched to", () => {
  const next = { switching: true };
  expect(waysOf([{ ...wifi, ...next }, relay]).map(switching)).toEqual([true, false]);
  expect(waysOf([{ ...wifi, ...next }, { ...cable, inUse: true }]).map(switching)).toEqual([false]);
});

test("a way can be removed unless it is the last one or the machine reports it itself", () => {
  const env = machine([wifi, relay, build]);
  expect(waysOf(env.routes).filter((way) => removable(env, way)).map((way) => way.key)).toEqual(["connect", "ssh://build"]);
  const single = machine([build]);
  expect(waysOf(single.routes).some((way) => removable(single, way))).toBe(false);
});
