import { expect, test } from "nsh/test";
import { local, remote, removed } from "../../../../EnvironmentFixtures";
import type { EnvironmentView, PeerLinkView, PeerListView } from "../../../store/types";
import { pathAt, peerLayout } from "./peerLayout";
import { linesFor, peerHealth } from "./peerLines";
import { linkNetwork, linkState, machineRoutes } from "./machineLink";
import { canAsk, signInRecovery } from "../presentation";
import { boundCamera, defaultCamera, dropTarget, mapRequest, zoomAt } from "./linkGesture";

const named = (envId: string) => remote.find((env) => env.envId === envId) as EnvironmentView;

test("each machine has one link state", () => {
  expect(linkState(local)).toBe("up");
  expect(linkState({ ...local, connection: "connecting" })).toBe("trying");
  expect(linkState({ ...local, connection: "offline" })).toBe("down");
  expect(linkState(named("studio"))).toBe("up");
  expect(linkState(named("build"))).toBe("trying");
  expect(linkState(named("unlinked"))).toBe("down");
  expect(linkState(removed)).toBe("refused");
  expect(linkState(named("lab"))).toBe("off");
});

test("a link that needs someone to act asks for attention, and a closed computer is quietly down", () => {
  for (const failure of ["approvalPending", "requestDenied", "daemonUpdateRequired", "clientUpdateRequired"] as const) {
    expect(linkState({ ...named("build"), failure })).toBe("refused");
  }
  expect(linkState({ ...named("build"), failure: "sharingOff" })).toBe("down");
});

test("the link names the route in use before any other", () => {
  expect(linkNetwork(named("studio"))).toBe("Tailscale");
  expect(linkNetwork(named("unlinked"))).toBe("S1 Connect");
  expect(linkNetwork({ ...named("lab"), routes: [] })).toBeUndefined();
});

test("parallel routes keep separate active, standby, failed and refused states", () => {
  const studio = named("studio");
  expect(machineRoutes(studio).map((route) => route.state)).toEqual(["up", "standby", "standby", "down", "refused"]);
  expect(machineRoutes({ ...studio, enabled: false }).every((route) => route.state === "off")).toBe(true);
  expect(machineRoutes(local)[0]?.state).toBe("up");
});

test("a way that was turned off leaves the map until it is used again", () => {
  const studio = named("studio");
  const routes = studio.routes.map((route) => ({ ...route, stopped: route.id !== "ssh", inUse: false }));
  expect(machineRoutes({ ...studio, routes }).map((route) => route.network)).toEqual(["SSH"]);
  expect(linkNetwork({ ...studio, routes })).toBe("SSH");
});

test("a refused account connection asks for sign-in and a refused direct connection offers pairing", () => {
  const studio = named("studio");
  const blocked = { ...studio, phase: "blocked", connection: "blocked", failure: "authentication" } as const;
  const account = named("unlinked").routes.map((route) => ({ ...route, signInRefused: true }));
  expect(signInRecovery(studio)).toBeUndefined();
  expect(signInRecovery({ ...blocked, enabled: false })).toBeUndefined();
  expect(signInRecovery({ ...blocked, failure: "sshAuthentication" })).toBeUndefined();
  expect(signInRecovery({ ...blocked, routes: [] })).toBeUndefined();
  expect(signInRecovery({ ...blocked, routes: account })).toBe("connect");
  expect(signInRecovery({ ...blocked, routes: [...account, ...studio.routes] })).toBe("pair");
  const barred = { ...blocked, failure: "deviceRemoved" } as const;
  expect([signInRecovery({ ...barred, routes: account }), canAsk({ ...barred, routes: account })]).toEqual([undefined, true]);
  const direct = studio.routes.filter((route) => !route.connect);
  expect([signInRecovery({ ...barred, routes: direct }), canAsk({ ...barred, routes: direct })]).toEqual(["pair", false]);
});

test("drag targets exclude the source, blank rows and removed machines", () => {
  const boxes = ["local", "studio", "build"].map((id, i) => ({ id, y: i * 60 + 24, height: 48 }));
  const target = (x: number, y: number) => dropTarget(boxes, 200, 500, "studio", { x, y });
  expect(target(270, 25)).toBe("local");
  expect(target(210, 145)).toBe("build");
  for (const point of [[241, 83], [400, 56], [410, 201], [185, 27]]) {
    expect(target(point[0] ?? 0, point[1] ?? 0)).toBeUndefined();
  }
  const marked = new Set(["local", "studio", "build", "removed"]);
  const request = (id?: string) => mapRequest(local, id, marked, [local, ...remote], [], undefined);
  expect(request("local")).toBeNull();
  expect(request("studio")?.selection).toEqual(["studio", "build"]);
  expect(request()?.selection).toEqual(["studio", "build"]);
  expect(request("lab")?.target).toBe("lab");
  expect(request("removed")).toBeNull();
  expect(mapRequest(local, "removed", new Set(), [local], [], undefined)).toBeNull();
});

test("zoom stays anchored at the cursor and the map never pans out of view", () => {
  const pivot = { x: 250, y: 80 };
  const zoomed = zoomAt(defaultCamera, 2, pivot);
  expect(zoomed).toEqual({ zoom: 2, x: -250, y: -80 });
  expect(zoomAt(zoomed, 0.5, pivot)).toEqual(defaultCamera);
  expect(boundCamera({ x: -900, y: 1000, zoom: 2 }, 520, 220, 200)).toEqual({ x: -520, y: 0, zoom: 2 });
});

const link = (envId: string): PeerLinkView => ({
  envId, grantId: "sample", label: envId, access: "readOnly", local: false, status: "reachable", canPair: false,
  urls: [], linkedAt: 1, expiresAt: 30_000, lastReachedAt: null, lastError: null,
});
const listed = (...links: PeerLinkView[]): PeerListView => ({ supported: true, error: null, links });

test("peer expiry is immediate and failure takes priority over a five-day renewal notice", () => {
  const day = 86_400_000;
  const item = { ...link("mac"), expiresAt: day * 7 };
  expect(peerHealth(item, 2 * day - 1)).toEqual({ kind: "reachable", days: null });
  expect(peerHealth(item, 2 * day)).toEqual({ kind: "reachable", days: 5 });
  expect(peerHealth(item, 7 * day - 1)).toEqual({ kind: "reachable", days: 1 });
  expect(peerHealth({ ...item, lastError: "noPermission" }, 6 * day)).toEqual({ kind: "failing", detail: "noPermission" });
  const offline = { ...item, status: "unreachable" as const, lastError: "offline" as const };
  expect(peerHealth(offline, 6 * day)).toEqual({ kind: "unreachable", detail: "offline" });
  expect(peerHealth(offline, 7 * day)).toEqual({ kind: "expired" });
  expect(peerHealth({ ...item, status: "expired" }, 1)).toEqual({ kind: "expired" });
});

test("agent links collapse opposite directions without merging their grants", () => {
  const saved = new Set(["local", "laptop"]);
  const outgoing = new Map([
    ["local", listed(link("laptop"))],
    ["laptop", listed({ ...link("canonical-id"), local: true, access: "fullAccess", status: "expired" })],
  ]);
  const graph = linesFor(saved, outgoing);
  expect(graph.unsaved).toEqual([]);
  expect(graph.lines.map((line) => line.id)).toEqual(["laptop:local"]);
  expect(graph.lines[0]?.first.link.access).toBe("readOnly");
  expect(graph.lines[0]?.reverse?.link.access).toBe("fullAccess");
  expect(graph.lines[0]?.reverse?.link.status).toBe("expired");
  outgoing.delete("local");
  const [remaining] = linesFor(saved, outgoing).lines;
  expect(remaining?.id).toBe(graph.lines[0]?.id);
  expect(remaining?.first.target).toBe("local");
  expect(remaining?.reverse).toBeUndefined();
});

test("unknown machines appear once, with an authorized path, until this app adds them", () => {
  const saved = new Set(["local", "laptop"]);
  const outgoing = new Map([
    ["local", listed(link("runner"))],
    ["laptop", listed({ ...link("runner"), canPair: true, access: "fullAccess" })],
    ["removed", listed(link("unrelated"))],
  ]);
  const graph = linesFor(saved, outgoing);
  expect(graph.unsaved.map((item) => [item.source, item.target])).toEqual([["laptop", "runner"]]);
  saved.add("runner");
  expect(linesFor(saved, outgoing).unsaved).toEqual([]);
});

test("access badges, wire hit areas and fallback rows keep the same endpoints", () => {
  const ids = ["local", "laptop", "builder", "mac", "server", "guest"];
  const outgoing = new Map(ids.map((source) => [source, listed(...ids.filter((id) => id !== source).map(link))]));
  const graph = linesFor(new Set(ids), outgoing);
  const rows = ids.map((id) => ({ id, height: 56 }));
  const layout = peerLayout(rows, graph.lines, 410, true);
  expect(layout.listed.length).toBeGreaterThan(0);
  expect([...layout.listed, ...layout.paths.map((path) => path.line)].map((line) => line.id).sort()).toEqual(graph.lines.map((line) => line.id).sort());
  for (const path of layout.paths) {
    expect(layout.boxes.every((box) => Math.abs(box.y - path.badge) >= box.height / 2 + 12)).toBe(true);
    expect(layout.paths.every((other) => other === path || Math.abs(other.badge - path.badge) >= 24)).toBe(true);
    expect(pathAt(layout.paths, 410, { x: 405, y: path.end }, 5)).toBe(path.line.id);
  }
  expect(pathAt(layout.paths, 410, { x: 180, y: 50 }, 6)).toBeNull();
  expect(peerLayout(rows, graph.lines, 12, false).listed).toEqual(graph.lines);
});
