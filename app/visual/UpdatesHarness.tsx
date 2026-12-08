import { mount, View } from "nsh";
import { t } from "nsh/i18n";
import { Window } from "nsh/desktop";
import { webOpened, webReceived, webClosed } from "../src/store/web";
import { UpdateDialogHost } from "../src/features/updates/dialog";
import { SidebarUpdate, UpdateResults } from "../src/features/updates/SidebarUpdate";
import { ComposerUpdateStatus, MachineUpdateButton, UpdateSubtitle } from "../src/features/updates/SettingsUpdates";
import { restoreLocale } from "../src/i18n/locale";
import { LOCAL } from "../src/store/session";
import { Button } from "../src/ui/Button";
import { ToastHost } from "../src/ui/Toast";

restoreLocale();

type Request = { id: string; op: string; params: { stage_only?: boolean; target_version?: string } };

let current = "0.0.9";
let updateVersion: string | undefined;
let committed = false;

function connect() {
  webOpened("updates-test", (frame: string) => {
    const request = JSON.parse(frame) as Request;
    const reply = (result: object) => webReceived(JSON.stringify({ id: request.id, ok: true, result }));
    switch (request.op) {
      case "hello":
        reply({
          daemon_name: "Fixture",
          daemon_version: current,
          version: { major: 1, minor: 0 },
          settings_write: true,
          update: { installation: "service", self_update: true, staging: true, channel: "stable" },
          update_outcome: committed ? { id: "update-1", from_version: "0.0.9", target_version: current, status: "committed" } : undefined,
        });
        break;
      case "env.subscribe":
        reply({ env_seq: 1, projects: [], threads: [], permissions: [], agents: [] });
        break;
      case "daemon.release":
        reply({ version: "0.2.0", channel: "stable" });
        break;
      case "daemon.update":
        reply({
          target_version: request.params.target_version,
          staged_only: request.params.stage_only,
          update_id: request.params.stage_only ? undefined : "update-1",
        });
        if (!request.params.stage_only) {
          updateVersion = request.params.target_version;
          webClosed();
        }
        break;
      default:
        webReceived(JSON.stringify({ id: request.id, ok: false, error: { code: "unknown_op" } }));
    }
  });
}

mount(() => (
  <Window id="updates-harness" title={t("updates.everything")}>
    <View class="gap-2 p-4">
      <Button label={t("updates.check")} testID="web-connect-daemon" onPress={connect} />
      <Button label={t("updates.restart")} testID="web-finish-restart" onPress={() => {
        if (!updateVersion) return;
        current = updateVersion;
        committed = true;
        connect();
      }} />
      <View class="w-[250px]"><SidebarUpdate closeDrawer={() => {}} /></View>
      <UpdateSubtitle envId={LOCAL} version />
      <MachineUpdateButton envId={LOCAL} />
      <ComposerUpdateStatus envId={LOCAL} testID="web-composer-update" />
      <UpdateDialogHost />
      <UpdateResults />
      <ToastHost />
    </View>
  </Window>
));
