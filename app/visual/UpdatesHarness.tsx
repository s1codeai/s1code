import { mount, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { Window } from "nsh/desktop";
import { webOpened, webReceived, webClosed } from "../src/store/web";
import { ConfirmHost } from "../src/shared/confirm";
import { UpdatePlan } from "../src/features/updates/dialog";
import { SidebarUpdate } from "../src/features/updates/SidebarUpdate";
import { UpdatedStrip } from "../src/features/updates/Updated";
import { watchUpdateResults } from "../src/features/updates/results";
import { AgentUpdateRow, FleetUpdateButton, UpdateSubtitle } from "../src/features/updates/SettingsUpdates";
import { machineChip } from "../src/features/composer/noticeChips";
import { NoticeChips } from "../src/ui/NoticeChips";
import { restoreLocale } from "../src/i18n/locale";
import { readStored } from "../src/lib/persisted";
import { LOCAL } from "../src/store/session";
import type { AgentMaintenanceView, UpdateMachineView } from "../src/store/types";
import { Button } from "../src/ui/Button";
import { Dialog } from "../src/ui/Dialog";
import { SettingGroup } from "../src/ui/Setting";
import { ToastHost } from "../src/ui/Toast";

restoreLocale();
watchUpdateResults();
const visualFixture = signal<string | null>(null);
void readStored("updatesVisualFixture").then(visualFixture.set);
const desktopFixture = signal(false);
void readStored("updatesDesktopFixture").then((value) => desktopFixture.set(value === "1"));

const exampleAgents: AgentMaintenanceView[] = [
  { agentId: "codex", name: "Codex", oneClick: false, status: "queued", progress: "Waiting for the package manager" },
  { agentId: "claude", name: "Claude Code", oneClick: false, status: "running", progress: "Validating the downloaded package" },
  { agentId: "opencode", name: "OpenCode", oneClick: true, status: "failed", latest: "1.2.0", current: "1.1.0",
    progress: "Stale progress line", output: "The update command exited with code 7", failure: { kind: "commandFailed", exitCode: 7 } },
];

const agentOnly: UpdateMachineView = {
  envId: "agent-only", label: "Build machine", agents: exampleAgents, running: 4, mismatch: false, updateAvailable: false,
};

const restart: UpdateMachineView = {
  ...agentOnly, envId: LOCAL, label: "Fixture", agents: [], running: 2, current: "0.0.9", target: "0.2.0", action: "update", updateAvailable: true,
};

function MachineChip() {
  const chip = machineChip(() => LOCAL, () => LOCAL, "web-machine-chip");
  return <NoticeChips testID="web-composer-update" chips={[chip()].filter((entry) => entry !== undefined)} />;
}

function VisualFixture() {
  const plan = signal(visualFixture() === "plan");
  return (
    <View class="mx-auto w-full max-w-[680px] p-4">
      <If when={visualFixture() === "progress"}>
        <SettingGroup label={t("updates.group")}>
          <Each of={exampleAgents} key={(agent) => agent.agentId}>
            {(agent) => <AgentUpdateRow machine={agentOnly} agent={agent()} showMachine />}
          </Each>
        </SettingGroup>
      </If>
      <Dialog testID="updates-fixture-dialog" open={plan()} size="wide" title={t("updates.everything")} dismissLabel={t("common.cancel")}
        onOpenChange={plan.set} actions={<Button label={t("updates.confirm")} variant="solid" />}>
        <UpdatePlan rows={[restart, agentOnly]} />
      </Dialog>
    </View>
  );
}

type Request = { id: string; op: string; params: { stage_only?: boolean; target_version?: string; update_id?: string } };

let current = "0.0.9";
let updateVersion: string | undefined;
let committed = false;
let finishDownload: (() => void) | undefined;
let failDownload: (() => void) | undefined;
let downloadProgress: ((percent?: number) => void) | undefined;

function connect() {
  const desktop = desktopFixture();
  const desktopCapability = committed ? {} : { capability: "available" };
  webOpened((frame: string) => {
    const request = JSON.parse(frame) as Request;
    const reply = (result: object) => webReceived(JSON.stringify({ id: request.id, ok: true, result }));
    switch (request.op) {
      case "hello":
        reply({
          daemon_name: "Fixture",
          daemon_version: current,
          version: { major: 1, minor: 0 },
          settings_write: true,
          update: desktop
            ? { installation: "app_bundled", desktop_update: desktopCapability.capability, channel: "stable" }
            : { installation: "service", self_update: true, staging: true, channel: "stable" },
          update_outcome: committed && !desktop ? { id: "update-1", from_version: "0.0.9", target_version: current, status: "committed" } : undefined,
        });
        break;
      case "env.subscribe":
        reply({
          env_seq: 1,
          projects: [],
          threads: committed ? [] : [{
            thread_id: "thread-running",
            project_id: "scratch",
            title: "Check the parser",
            agent_id: "fake",
            permission_mode: "approval-required",
            status: "running",
            last_seq: 0,
            created_at: 0,
            updated_at: 0,
          }],
          permissions: [],
          agents: [],
          desktop_update: desktop ? desktopCapability : undefined,
        });
        break;
      case "agent.refresh":
        reply([]);
        break;
      case "daemon.release":
        reply({ version: "0.2.0", channel: "stable" });
        break;
      case "desktopUpdate.prepare": {
        let sequence = 1;
        const state = (phase: string, percent?: number) => webReceived(JSON.stringify({
          stream: "env", seq: ++sequence, event: { type: "daemon_update_changed", update: null,
            desktop: { capability: "available", update: { update_id: "desktop-1", target_version: request.params.target_version,
              channel: "stable", phase, progress_percent: percent } } },
        }));
        reply({ update_id: "desktop-1" });
        downloadProgress = (percent) => state("downloading", percent);
        updateVersion = request.params.target_version;
        finishDownload = () => state("ready");
        downloadProgress();
        break;
      }
      case "desktopUpdate.commit":
        if (request.params.update_id !== "desktop-1") throw new Error("Unexpected desktop update token");
        reply({});
        webClosed();
        break;
      case "daemon.update": {
        if (!request.params.stage_only) {
          reply({ target_version: request.params.target_version, staged_only: false, update_id: "update-1" });
          webClosed();
          break;
        }
        let sequence = 1;
        downloadProgress = (percent) => webReceived(JSON.stringify({
          stream: "env", seq: ++sequence, event: { type: "daemon_update_changed", update: {
            target_version: request.params.target_version, phase: "downloading", progress_percent: percent,
          } },
        }));
        downloadProgress();
        finishDownload = () => {
          updateVersion = request.params.target_version;
          reply({ target_version: updateVersion, staged_only: true });
        };
        failDownload = () => {
          webReceived(JSON.stringify({
            stream: "env", seq: ++sequence, event: { type: "daemon_update_changed", update: {
              target_version: request.params.target_version, phase: "failed", failure: { code: "download_failed" },
            } },
          }));
          webReceived(JSON.stringify({ id: request.id, ok: false, error: { code: "internal" } }));
        };
        break;
      }
      default:
        webReceived(JSON.stringify({ id: request.id, ok: false, error: { code: "unknown_op" } }));
    }
  });
}

mount(() => (
  <Window id="updates-harness" title={t("updates.everything")}>
    <If when={visualFixture()} else={<WebFixture />}><VisualFixture /></If>
  </Window>
));

function WebFixture() {
  return (
    <View class="gap-2 p-4">
      <Button label={t("updates.check")} testID={desktopFixture() ? "web-connect-desktop" : "web-connect-daemon"} onPress={connect} />
      <Button label={t("updates.percent", { percent: 64 })} testID="web-download-progress" onPress={() => downloadProgress?.(64)} />
      <Button label={t("updates.confirm")} testID="web-finish-download" onPress={() => finishDownload?.()} />
      <Button label={t("updates.retry")} testID="web-fail-download" onPress={() => failDownload?.()} />
      <Button label={t("updates.restart")} testID="web-finish-restart" onPress={() => {
        if (!updateVersion) return;
        current = updateVersion;
        committed = true;
        connect();
      }} />
      <View class="@container w-[250px] flex-row items-center justify-end gap-1.5">
        <UpdatedStrip />
        <SidebarUpdate />
      </View>
      <UpdateSubtitle envId={LOCAL} version />
      <FleetUpdateButton />
      <MachineChip />
      <ConfirmHost />
      <ToastHost />
    </View>
  );
}
