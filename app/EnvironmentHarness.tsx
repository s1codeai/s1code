import { mount, Scroll, View } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { EnvironmentsSection } from "./src/features/environments/EnvironmentsSection";
import type { RelayAvailability } from "./src/features/environments/map/relayAvailability";
import { restoreLocale } from "./src/i18n/locale";
import { ConfirmHost } from "./src/shared/confirm";
import type { ConnectEnvironmentView, EnvironmentView, RouteView } from "./src/store/types";
import { restoreTheme } from "./src/ui/appearance";
import { Button } from "./src/ui/Button";
import { SettingRow } from "./src/ui/Setting";

const route = (id: string, network: RouteView["network"], fields: Partial<RouteView> = {}): RouteView => ({
  id, network, origin: `https://${id}.example`, connect: false, inUse: false, signInRefused: false, learned: false,
  ...fields,
});

const environment = (envId: string, label: string, fields: Partial<EnvironmentView> = {}): EnvironmentView => ({
  envId, label, advertisedLabel: label, kind: "remote", enabled: true, pinned: false,
  phase: "connected", connection: "online", transport: "webSocket", routes: [], sshTargets: [], attempt: 0,
  ...fields,
});

const local = environment("local", "This Mac", { kind: "local", transport: "local" });
const remote = [
  environment("studio", "Studio", {
    pinned: true,
    activeRoute: "tailnet",
    routes: [
      route("tailnet", "tailnet", { inUse: true }),
      route("lan", "lan", { learned: true }),
      route("internet", "public", { signInRefused: true }),
    ],
  }),
  environment("build", "Build server", {
    phase: "backoff", connection: "reconnecting", attempt: 3, retryAt: Date.now() + 60_000, failure: "dns",
    routes: [route("build-lan", "lan")],
    diagnosis: { headline: "backoff", cause: "dns", failedHop: "socket", steps: ["checkNetwork", "retry"] },
  }),
  environment("unlinked", "Old workstation", {
    phase: "backoff", connection: "reconnecting", attempt: 8, retryAt: Date.now() + 60_000, transport: "connect", failure: "notLinked",
    routes: [route("relay", "public", { connect: true })],
  }),
  environment("lab", "Lab", { enabled: false, phase: "available", connection: "available", routes: [route("lab-lan", "lan")] }),
];
const cloud: ConnectEnvironmentView[] = [
  { envId: "spare", label: "Spare Mac", origin: "https://spare.example", linkedAt: "", pinned: false, paired: false, currentHost: false, managedTunnel: true },
];
const availability = new Map<string, RelayAvailability>([["spare", { kind: "online" }]]);

restoreLocale();
restoreTheme();

export default mount(() => (
  <Window id="environment-harness" title={t("app.title")}>
    <Scroll class="h-full bg-background" contentClass="items-center">
      <View class="w-full max-w-[1080px] p-6">
        <EnvironmentsSection
          local={local}
          remote={remote}
          cloud={cloud}
          relayAvailability={availability}
          localDetails={() => <SettingRow title={t("settings.env.thisMac")} description={t("settings.env.online")} />}
          add={<Button variant="outline" icon="plus" label={t("remote.add")} />}
        />
      </View>
      <ConfirmHost />
    </Scroll>
  </Window>
));
