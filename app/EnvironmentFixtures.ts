import type { RelayAvailability } from "./src/features/environments/map/relayAvailability";
import type { ConnectEnvironmentView, EnvironmentView, RouteView } from "./src/store/types";

const route = (id: string, network: RouteView["network"], fields: Partial<RouteView> = {}): RouteView => ({
  id, network, origin: `https://${id}.example`, connect: false, inUse: false, switching: false, signInRefused: false, stopped: false, learned: false,
  ...fields,
});

const environment = (envId: string, label: string, fields: Partial<EnvironmentView> = {}): EnvironmentView => ({
  threadHandoff: true, manageLinks: true, sourceControlWrite: true, watchPullRequests: true,
  envId, label, advertisedLabel: label, kind: "remote", enabled: true, pinned: false,
  phase: "connected", connection: "online", transport: "webSocket", routes: [], sshTargets: [], attempt: 0,
  ...fields,
});

export const local = environment("local", "Notebook", { machineId: "notebook", kind: "local", transport: "local" });
export const remote = [
  environment("studio", "Studio", {
    pinned: true,
    activeRoute: "tailnet",
    routes: [
      route("tailnet", "tailnet", { inUse: true }),
      route("ssh", "ssh", { origin: "ssh://me@studio" }),
      route("relay", "public", { connect: true }),
      route("lan", "lan", { learned: true, lastOutcome: { hop: "socket", cause: "timeout" } }),
      route("internet", "public", { signInRefused: true }),
    ],
  }),
  environment("build", "Build server", {
    phase: "backoff", connection: "reconnecting", attempt: 3, retryAt: Date.now() + 60_000, failure: "dns",
    routes: [route("build-lan", "lan")],
    diagnosis: { headline: "backoff", cause: "dns", failedHop: "socket", step: "checkHost" },
  }),
  environment("unlinked", "Old workstation", {
    phase: "backoff", connection: "reconnecting", attempt: 8, retryAt: Date.now() + 60_000, transport: "connect", failure: "notLinked",
    routes: [route("relay", "public", { connect: true })],
  }),
  environment("lab", "Lab", { enabled: false, phase: "available", connection: "available", routes: [route("lab-lan", "lan")] }),
];
export const removed = environment("travel", "Travel laptop", {
  phase: "blocked", connection: "blocked", attempt: 1, transport: "connect", failure: "deviceRemoved",
  routes: [route("relay", "public", { connect: true })],
});
export const crowd = ["Render studio", "Office", "Archive"].map((label, index) => environment(`crowd-${index}`, label));
export const cloud: ConnectEnvironmentView[] = [
  { envId: "spare", label: "Spare Mac", origin: "https://spare.example", linkedAt: "", pinned: false, paired: false, currentHost: false, managedTunnel: true },
];
export const availability = new Map<string, RelayAvailability>([["spare", { kind: "online" }]]);
