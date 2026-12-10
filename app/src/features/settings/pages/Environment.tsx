import { platform, View } from "nsh";
import { t } from "nsh/i18n";
import { desktopText } from "../../../i18n/locale";
import { PathRow, Row, settingText, SwitchRow, Target } from "../rows";
import { formatDuration } from "../../../i18n/format";
import { saveMaintenance } from "../../../store/settings";
import { LOCAL, localEnvironment, remoteEnvironments, settings, isLive, localOnline } from "../../../store/session";
import type { DaemonInfoView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Glyph, type GlyphKind } from "../../../ui/Glyph";
import { Menu, MenuIconTrigger } from "../../../ui/Menu";
import { SettingGroup } from "../../../ui/Setting";
import { Txt } from "../../../ui/Txt";
import { currentDaemonInfo, restartingDaemon, restartLocalDaemon } from "../daemon";
import { targetRow } from "../navigation";
import { SettingDisclosure } from "../SettingDisclosure";
import { shortPath } from "../../../shared/names";
import { failureText } from "../../../shared/failures";
import { ConnectCard } from "../../environments/Account";
import { openPairDialog } from "../../environments/actions";
import { useCloudEnvironments } from "../../environments/CloudRows";
import { MachineMenuItems } from "../../environments/EnvironmentDetails";
import { EnvironmentsSection, remoteEntry } from "../../environments/EnvironmentsSection";
import { MachineUpdateButton, UpdateSubtitle } from "../../updates/SettingsUpdates";
import { useRelayAvailability } from "../../environments/map/relayAvailability";

const rows = {
  restart: settingText("settings.env.restart", { aliases: [platform.os === "windows" ? "env.thisPC" : "settings.env.thisMac"] }),
  process: settingText("settings.env.process", { keywords: ["pid"] }),
  dataDir: settingText("settings.env.dataDir", { aliases: ["settings.env.details"] }),
  file: settingText("settings.env.settingsFile"),
  database: settingText("settings.env.database"),
  logs: settingText("settings.env.logs"),
  socket: settingText("settings.env.socket"),
  shell: settingText("settings.env.path", { keywords: ["shell", "login"] }),
  keepAwake: settingText("settings.env.keepAwake"),
  addRemote: settingText("remote.add", { aliases: ["settings.group.remote", "remote.pair.title"], keywords: ["pair", "tailscale", "remote", "s1 connect", "relay"] }),
};

const detailRows = [rows.process, rows.dataDir, rows.file, rows.database, rows.logs, rows.socket, rows.shell];

function daemonRows(daemon: DaemonInfoView) {
  return [
    rows.process,
    rows.dataDir,
    rows.database,
    rows.socket,
    ...(daemon.settingsPath ? [rows.file] : []),
    ...(daemon.logPath ? [rows.logs] : []),
    ...(daemon.shellPath ? [rows.shell] : []),
  ];
}

export const environmentRows = () => {
  const daemon = currentDaemonInfo();
  return [
    rows.restart,
    rows.addRemote,
    ...remoteEnvironments().map(remoteEntry),
    ...(daemon ? daemonRows(daemon) : []),
    rows.keepAwake,
  ];
};

function statusLine(daemon: DaemonInfoView): string {
  return t("settings.env.statusLine", {
    version: daemon.daemonVersion,
    uptime: formatDuration(Date.now() - daemon.startedAt),
  });
}

function LocalDetails() {
  const connectionGlyph = (): GlyphKind => {
    if (localOnline()) return "success";
    return localEnvironment()?.connection === "connecting" ? "spin" : "destructive";
  };
  const connectionLine = () => {
    const state = localOnline() ? t("settings.env.online") : t("settings.env.offline");
    const daemon = currentDaemonInfo();
    return daemon ? t("settings.env.onlineLine", { state, detail: statusLine(daemon) }) : state;
  };
  const restartUnavailable = () => currentDaemonInfo()?.restartUnavailable;
  return (
    <Row
      entry={rows.restart}
      title={desktopText("settings.env.thisMac")}
      detail={
        <View class="gap-0.5">
          <View class="flex-row items-center gap-1.5">
            <Glyph kind={connectionGlyph()} />
            <Txt size="small" tone="3" lines={1} shrink testID="env-status">
              {connectionLine()}
            </Txt>
          </View>
          <If when={restartUnavailable()}>
            {(reason) => <Txt size="small" tone="3" lines={2}>{failureText(reason())}</Txt>}
          </If>
          <UpdateSubtitle envId={LOCAL} version={!currentDaemonInfo()} />
        </View>
      }
    >
      <MachineUpdateButton envId={LOCAL} />
      <Button
        variant="outline"
        icon="refresh"
        label={t("settings.env.restart")}
        disabled={!isLive() || restartingDaemon() || Boolean(restartUnavailable())}
        busy={restartingDaemon()}
        onPress={restartLocalDaemon}
        testID="env-restart"
      />
      <If when={localEnvironment()}>
        {(env) => (
          <Menu label={t("remote.more")} align="end" width="narrow"
            trigger={<MenuIconTrigger icon="more" size={26} iconSize={16} label={t("remote.more")} testID="env-local-menu" />}>
            <MachineMenuItems env={env()} />
          </Menu>
        )}
      </If>
    </Row>
  );
}

function DaemonDetails(props: { daemon: DaemonInfoView }) {
  const target = () => targetRow();
  const reveal = () => detailRows.some((entry) => entry.id === target());
  return (
    <SettingDisclosure title={t("settings.env.details")} testID="env-details" reveal={reveal()}>
      <Row dense entry={rows.process}>
        <Txt size="code" tone="3" lines={1} testID="env-process">{t("settings.env.pid", { pid: props.daemon.pid })}</Txt>
      </Row>
      <PathRow entry={rows.dataDir} path={props.daemon.home} display={shortPath(props.daemon.home)} testID="env-path-home" />
      <If when={props.daemon.settingsPath}>
        <PathRow entry={rows.file} path={props.daemon.settingsPath} display={shortPath(props.daemon.settingsPath)} />
      </If>
      <PathRow entry={rows.database} path={props.daemon.databasePath} display={shortPath(props.daemon.databasePath)} />
      <If when={props.daemon.logPath}>
        <PathRow entry={rows.logs} path={props.daemon.logPath} display={shortPath(props.daemon.logPath)} />
      </If>
      <PathRow entry={rows.socket} path={props.daemon.socket} display={shortPath(props.daemon.socket)} reveal={false} />
      <If when={props.daemon.shellPath}>
        <PathRow entry={rows.shell} path={props.daemon.shellPath} reveal={false} />
      </If>
    </SettingDisclosure>
  );
}

export function EnvironmentPage() {
  const cloud = useCloudEnvironments();
  const relayAvailability = useRelayAvailability(cloud.loaded, cloud.notAdded);
  return (
    <View testID="settings-page-environment">
      <EnvironmentsSection
        local={localEnvironment()}
        remote={remoteEnvironments()}
        cloud={cloud.notAdded()}
        relayAvailability={relayAvailability()}
        localDetails={() => <LocalDetails />}
        account={<ConnectCard list={cloud.loaded()} />}
        onAdd={cloud.settled() ? openPairDialog : undefined}
        add={
          <Target entry={rows.addRemote}>
            <Button variant="outline" icon="plus" label={rows.addRemote.label()} onPress={openPairDialog} testID="env-remote-add" />
          </Target>
        }
      />
      <SettingGroup label={t("settings.group.daemon")}>
        <SwitchRow
          entry={rows.keepAwake}
          description={t("settings.env.keepAwakeHint")}
          testID="setting-keep-awake"
          checked={settings().keepAwake}
          disabled={!localOnline()}
          save={(checked) => saveMaintenance({ keepAwake: checked }, LOCAL)}
        />
        <If when={currentDaemonInfo()}>
          {(daemon) => <DaemonDetails daemon={daemon()} />}
        </If>
      </SettingGroup>
    </View>
  );
}
