import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { Row, settingText, type SettingEntry } from "../rows";
import { formatDuration } from "../../../i18n/format";
import { daemonInfo, restartDaemon, saveMaintenance } from "../../../store/settings";
import { localEnvironment, onLocalConnectionChanged, settings, source } from "../../../store/session";
import type { DaemonInfoView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Glyph } from "../../../ui/Glyph";
import { IconButton } from "../../../ui/IconButton";
import { SettingBlock, SettingCard, SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { Switch } from "../../../ui/Switch";
import { Txt } from "../../../ui/Txt";
import { saveSetting } from "../save";
import { copyText, persist, reveal } from "../../../shared/feedback";
import { shortPath } from "../../../shared/names";

const info = signal<DaemonInfoView | null>(null);
const restarting = signal(false);

export function loadDaemonInfo() {
  if (source() !== "live") return;
  void daemonInfo().then((next) => info.set(next));
}

export const currentDaemonInfo = () => info();

const rows = {
  restart: settingText("settings.env.restart", { aliases: ["settings.env.thisMac"] }),
  dataDir: settingText("settings.env.dataDir", { aliases: ["settings.group.paths"] }),
  file: settingText("settings.env.settingsFile"),
  database: settingText("settings.env.database"),
  logs: settingText("settings.env.logs"),
  socket: settingText("settings.env.socket"),
  shell: settingText("settings.env.path", { aliases: ["settings.group.shell"] }),
  keepAwake: settingText("settings.env.keepAwake"),
};

export const environmentRows = () => {
  const daemon = info();
  return [
    rows.restart,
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

function restart() {
  restarting.set(true);
  let dropped = false;
  const stop = onLocalConnectionChanged((connection) => {
    if (connection !== "online") dropped = true;
    else if (dropped) finish();
  });
  function finish() {
    stop();
    restarting.set(false);
  }
  const pending = restartDaemon();
  pending.then((result) => {
    if (!result.ok) finish();
  }, finish);
  persist(pending);
}

export function EnvironmentPage() {
  const online = () => localEnvironment()?.connection === "online";
  return (
    <View testID="settings-page-environment">
      <SettingsHeader title={t("settings.page.environment")} description={t("settings.environmentHint")} />
      <View class="pt-6">
        <SettingCard>
          <Row
            entry={rows.restart}
            title={t("settings.env.thisMac")}
            detail={
              <View class="flex-row items-center gap-1.5">
                <Glyph kind={online() ? "success" : localEnvironment()?.connection === "connecting" ? "spin" : "destructive"} />
                <Txt size="small" tone="3" lines={1} shrink>
                  {info()
                      ? t("settings.env.onlineLine", {
                          state: online() ? t("settings.env.online") : t("settings.env.offline"),
                          detail: statusLine(info() as DaemonInfoView),
                        })
                      : online()
                        ? t("settings.env.online")
                        : t("settings.env.offline")}
                </Txt>
              </View>
            }
          >
            <Button
              variant="outline"
              icon="refresh"
              label={t("settings.env.restart")}
              disabled={source() !== "live" || restarting()}
              busy={restarting()}
              onPress={restart}
              testID="env-restart"
            />
          </Row>
        </SettingCard>
      </View>
      <If when={info()}>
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
        <Row entry={rows.keepAwake} description={t("settings.env.keepAwakeHint")}>
          <Switch
            testID="setting-keep-awake"
            label={t("settings.env.keepAwake")}
            checked={settings().keepAwake}
            disabled={source() !== "live"}
            onChange={(checked) => saveSetting(saveMaintenance({ keepAwake: checked }))}
          />
        </Row>
      </SettingGroup>
    </View>
  );
}
