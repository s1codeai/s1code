import { expect, test } from "nsh/test";
import { local, remote } from "../../../../EnvironmentFixtures";
import type { EnvironmentView, PeerLinkView, PeerListView } from "../../../store/types";
import { linesFor, peerHealth } from "./peerLines";
import { linkNetwork, linkState } from "./machineLink";

const named = (envId: string) => remote.find((env) => env.envId === envId) as EnvironmentView;

test("each machine has one link state", () => {
  expect(linkState(local)).toBe("up");
  expect(linkState({ ...local, connection: "connecting" })).toBe("trying");
  expect(linkState({ ...local, connection: "offline" })).toBe("down");
  expect(linkState(named("studio"))).toBe("up");
  expect(linkState(named("build"))).toBe("trying");
  expect(linkState(named("unlinked"))).toBe("refused");
  expect(linkState(named("lab"))).toBe("off");
});

test("a link waiting for approval or an update asks for attention instead of retrying", () => {
  for (const failure of ["approvalPending", "daemonUpdateRequired", "clientUpdateRequired"] as const) {
    expect(linkState({ ...named("build"), failure })).toBe("refused");
  }
});

test("the link names the route in use before any other", () => {
  expect(linkNetwork(named("studio"))).toBe("Tailscale");
  expect(linkNetwork(named("unlinked"))).toBe("S1 Connect");
  expect(linkNetwork({ ...named("lab"), routes: [] })).toBeUndefined();
});

const link = (envId: string): PeerLinkView => ({
  envId, label: envId, access: "readOnly", local: false, status: "reachable", canPair: false,
  urls: [], expiresAt: 30_000, lastReachedAt: null, lastError: null,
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
