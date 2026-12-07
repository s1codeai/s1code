import { View } from "nsh";
import { t } from "nsh/i18n";
import { Row, settingText, SwitchRow, Target, type SettingEntry } from "../rows";
import { formatDuration } from "../../../i18n/format";
import { saveMaintenance } from "../../../store/settings";
import { localEnvironment, remoteEnvironments, settings, isLive, localOnline } from "../../../store/session";
import type { DaemonInfoView, EnvironmentView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Glyph, type GlyphKind } from "../../../ui/Glyph";
import { IconButton } from "../../../ui/IconButton";
import { SettingBlock, SettingCard, SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { Txt } from "../../../ui/Txt";
import { currentDaemonInfo, restartingDaemon, restartLocalDaemon } from "../daemon";
import { copyText, reveal } from "../../../shared/feedback";
import { shortPath } from "../../../shared/names";
import { failureText } from "../../../shared/failures";
import { activeRoute, connectionDetail, networkNames } from "../../../shared/connection";
import { environmentName } from "../../../shared/names";
import { forget, openPairDialog, retry } from "../../environments/actions";

const rows = {
  restart: settingText("settings.env.restart", { aliases: ["settings.env.thisMac"] }),
  dataDir: settingText("settings.env.dataDir", { aliases: ["settings.group.paths"] }),
  file: settingText("settings.env.settingsFile"),
  database: settingText("settings.env.database"),
  logs: settingText("settings.env.logs"),
  socket: settingText("settings.env.socket"),
  shell: settingText("settings.env.path", { aliases: ["settings.group.shell"] }),
  keepAwake: settingText("settings.env.keepAwake"),
  addRemote: settingText("remote.add", { aliases: ["settings.group.remote", "remote.pair.title"], keywords: ["pair", "tailscale", "remote"] }),
};

const remoteNone = settingText("remote.none");

const remoteEntry = (env: EnvironmentView) => settingText("settings.group.remote", { scope: env.envId, label: environmentName(env) });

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

const remoteGlyphs: Record<EnvironmentView["connection"], GlyphKind> = {
  online: "success",
  connecting: "spin",
  reconnecting: "spin",
  available: "idle",
  offline: "destructive",
  blocked: "destructive",
};

function RemoteRow(props: { env: EnvironmentView }) {
  const route = () => activeRoute(props.env);
  const canRetry = () => props.env.connection !== "online" && props.env.connection !== "connecting";
  return (
    <Row
      entry={remoteEntry(props.env)}
      testID={`env-remote-${props.env.envId}`}
      detail={
        <View class="gap-0.5">
          <View class="flex-row items-center gap-1.5">
            <Glyph kind={remoteGlyphs[props.env.connection]} />
            <Txt size="small" tone="3" lines={1} shrink testID={`env-remote-status-${props.env.envId}`}>
              {connectionDetail(props.env)}
            </Txt>
          </View>
          <Each of={props.env.routes} key={(entry) => entry.id}>
            {(entry) => (
              <Txt size="code" tone={entry().id === route()?.id ? "2" : "3"} lines={1} shrink>
                {t("route.line", { network: networkNames[entry().network](), origin: entry().origin })}
              </Txt>
            )}
          </Each>
        </View>
      }
    >
      <If when={canRetry()}>
        <IconButton
          icon="refresh"
          size={26}
          iconSize={14}
          label={t("remote.retry")}
          onPress={() => retry(props.env)}
          testID={`env-remote-retry-${props.env.envId}`}
        />
      </If>
      <IconButton
        icon="trash"
        size={26}
        iconSize={14}
        label={t("remote.forget.action")}
        onPress={() => void forget(props.env)}
        testID={`env-remote-forget-${props.env.envId}`}
      />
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

export function EnvironmentPage() {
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
    <View testID="settings-page-environment">
      <SettingsHeader title={t("settings.page.environment")} description={t("settings.environmentHint")} />
      <View class="pt-6">
        <SettingCard>
          <Row
            entry={rows.restart}
            title={t("settings.env.thisMac")}
            effect={restartUnavailable() ? failureText(restartUnavailable()) : undefined}
            detail={
              <View class="flex-row items-center gap-1.5">
                <Glyph kind={connectionGlyph()} />
                <Txt size="small" tone="3" lines={1} shrink testID="env-status">
                  {connectionLine()}
                </Txt>
              </View>
            }
          >
            <Button
              variant="outline"
              icon="refresh"
              label={t("settings.env.restart")}
              disabled={!isLive() || restartingDaemon() || Boolean(restartUnavailable())}
              busy={restartingDaemon()}
              onPress={restartLocalDaemon}
              testID="env-restart"
            />
          </Row>
        </SettingCard>
      </View>
      <SettingGroup
        label={t("settings.group.remote")}
        testID="env-remote-group"
        trailing={
          <Target entry={rows.addRemote}>
            <Button variant="outline" icon="plus" label={rows.addRemote.label()} onPress={openPairDialog} testID="env-remote-add" />
          </Target>
        }
      >
        <If
          when={remoteEnvironments().length > 0}
          else={<Row entry={remoteNone} title={t("remote.none")} description={t("remote.noneHint")} testID="env-remote-empty" />}
        >
          <Each of={remoteEnvironments()} key={(env) => env.envId}>
            {(env) => <RemoteRow env={env()} />}
          </Each>
        </If>
      </SettingGroup>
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
