import { View } from "nsh";
import { t } from "nsh/i18n";
import { Row, settingText, SwitchRow, Target, type SettingEntry } from "../rows";
import { formatDuration } from "../../../i18n/format";
import { saveMaintenance } from "../../../store/settings";
import { LOCAL, localEnvironment, remoteEnvironments, settings, isLive, localOnline } from "../../../store/session";
import type { DaemonInfoView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Glyph, type GlyphKind } from "../../../ui/Glyph";
import { IconButton } from "../../../ui/IconButton";
import { SettingBlock, SettingGroup } from "../../../ui/Setting";
import { Txt } from "../../../ui/Txt";
import { currentDaemonInfo, restartingDaemon, restartLocalDaemon } from "../daemon";
import { copyText, reveal } from "../../../shared/feedback";
import { shortPath } from "../../../shared/names";
import { failureText } from "../../../shared/failures";
import { openPairDialog } from "../../environments/actions";
import { useCloudEnvironments } from "../../environments/CloudRows";
import { EnvironmentsSection, remoteEntry } from "../../environments/EnvironmentsSection";
import { MachineUpdateButton, UpdateSubtitle } from "../../updates/SettingsUpdates";
import { useRelayAvailability } from "../../environments/map/relayAvailability";

const rows = {
  restart: settingText("settings.env.restart", { aliases: ["settings.env.thisMac"] }),
  dataDir: settingText("settings.env.dataDir", { aliases: ["settings.group.paths"] }),
  file: settingText("settings.env.settingsFile"),
  database: settingText("settings.env.database"),
  logs: settingText("settings.env.logs"),
  socket: settingText("settings.env.socket"),
  shell: settingText("settings.env.path", { aliases: ["settings.group.shell"] }),
  keepAwake: settingText("settings.env.keepAwake"),
  addRemote: settingText("remote.add", { aliases: ["settings.group.remote", "remote.pair.title"], keywords: ["pair", "tailscale", "remote", "s1 connect", "relay"] }),
};

export const environmentRows = () => {
  const daemon = currentDaemonInfo();
  return [
    rows.restart,
    rows.addRemote,
    ...remoteEnvironments().map(remoteEntry),
    ...(daemon ? [
      rows.dataDir,
      rows.database,
      rows.socket,
      ...(daemon.settingsPath ? [rows.file] : []),
      ...(daemon.logPath ? [rows.logs] : []),
      ...(daemon.shellPath ? [rows.shell] : []),
    ] : []),
    rows.keepAwake,
  ];
};

function PathRow(props: { entry: SettingEntry; path: string; testID?: string; reveal?: boolean }) {
  return (
    <Row entry={props.entry} testID={props.testID}>
      <View class="max-w-[300px] shrink">
        <Txt size="code" tone="2" lines={1} shrink>
          {shortPath(props.path)}
        </Txt>
      </View>
      <IconButton icon="copy" size={26} iconSize={14} label={t("settings.env.copy")} onPress={() => copyText(props.path)} />
      <If when={props.reveal !== false}>
        <IconButton icon="external" size={26} iconSize={14} label={t("settings.env.reveal")} onPress={() => reveal(props.path)} />
      </If>
    </Row>
  );
}

function statusLine(daemon: DaemonInfoView): string {
  return t("settings.env.statusLine", {
    version: daemon.daemonVersion,
    pid: daemon.pid,
    uptime: formatDuration(Date.now() - daemon.startedAt),
  });
}

function LocalDetails(props: { stacked: boolean }) {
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
  const restart = () => (
    <Button
      variant="outline"
      icon="refresh"
      label={t("settings.env.restart")}
      disabled={!isLive() || restartingDaemon() || Boolean(restartUnavailable())}
      busy={restartingDaemon()}
      onPress={restartLocalDaemon}
      testID="env-restart"
    />
  );
  return (
    <Row
      entry={rows.restart}
      title={t("settings.env.thisMac")}
      effect={restartUnavailable() ? failureText(restartUnavailable()) : undefined}
      body={props.stacked ? <View class="items-start gap-1.5">{restart()}<MachineUpdateButton envId={LOCAL} /></View> : undefined}
      detail={
        <View class="gap-0.5">
          <View class="flex-row items-center gap-1.5">
            <Glyph kind={connectionGlyph()} />
            <Txt size="small" tone="3" lines={props.stacked ? undefined : 1} shrink testID="env-status">
              {connectionLine()}
            </Txt>
          </View>
          <UpdateSubtitle envId={LOCAL} version={!currentDaemonInfo()} />
        </View>
      }
    >
      {props.stacked ? undefined : <>{restart()}<MachineUpdateButton envId={LOCAL} /></>}
    </Row>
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
        localDetails={(stacked) => <LocalDetails stacked={stacked} />}
        add={
          <Target entry={rows.addRemote}>
            <Button variant="outline" icon="plus" label={rows.addRemote.label()} onPress={openPairDialog} testID="env-remote-add" />
          </Target>
        }
      />
      <If when={currentDaemonInfo()}>
        {(daemon) => (
          <>
            <SettingGroup label={t("settings.group.paths")}>
              <PathRow entry={rows.dataDir} path={daemon().home} testID="env-path-home" />
              <If when={daemon().settingsPath}>
                <PathRow entry={rows.file} path={daemon().settingsPath} />
              </If>
              <PathRow entry={rows.database} path={daemon().databasePath} />
              <If when={daemon().logPath}>
                <PathRow entry={rows.logs} path={daemon().logPath} />
              </If>
              <PathRow entry={rows.socket} path={daemon().socket} reveal={false} />
            </SettingGroup>
            <If when={daemon().shellPath}>
              <SettingGroup label={t("settings.group.shell")}>
                <Row entry={rows.shell} description={t("settings.env.shellPathHint")}>
                  <IconButton icon="copy" size={26} iconSize={14} label={t("settings.env.copy")} onPress={() => copyText(daemon().shellPath)} />
                </Row>
                <SettingBlock>
                  <Txt size="code" tone="2">
                    {daemon().shellPath.split(":").join(":​")}
                  </Txt>
                </SettingBlock>
              </SettingGroup>
            </If>
          </>
        )}
      </If>
      <SettingGroup label={t("settings.group.power")}>
        <SwitchRow
          entry={rows.keepAwake}
          description={t("settings.env.keepAwakeHint")}
          testID="setting-keep-awake"
          checked={settings().keepAwake}
          disabled={!isLive()}
          save={(checked) => saveMaintenance({ keepAwake: checked })}
        />
      </SettingGroup>
    </View>
  );
}
