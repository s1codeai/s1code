import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatDuration } from "../../../i18n/format";
import {
  daemonInfo,
  localEnvironment,
  onLocalConnectionChanged,
  restartDaemon,
  saveMaintenance,
  settings,
  source,
  type DaemonInfoView,
} from "../../../store/client";
import { Button } from "../../../ui/Button";
import { Glyph } from "../../../ui/Glyph";
import { IconButton } from "../../../ui/IconButton";
import { SettingBlock, SettingCard, SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { Switch } from "../../../ui/Switch";
import { Txt } from "../../../ui/Txt";
import { copyText, persist, reveal } from "../../shell/feedback";
import { shortPath } from "../../shell/names";

const info = signal<DaemonInfoView | null>(null);
const restarting = signal(false);

export function loadDaemonInfo() {
  if (source() !== "live") return;
  void daemonInfo().then((next) => info.set(next));
}

export const currentDaemonInfo = () => info();

function PathRow(props: { title: string; path: string; testID?: string; reveal?: boolean }) {
  return (
    <SettingRow title={props.title} testID={props.testID}>
      <View class="max-w-[300px] shrink">
        <Txt size="code" tone="2" lines={1} shrink>
          {shortPath(props.path)}
        </Txt>
      </View>
      <IconButton icon="copy" size={26} iconSize={14} label={t("settings.env.copy")} onPress={() => copyText(props.path)} />
      <If when={props.reveal !== false}>
        <IconButton icon="external" size={26} iconSize={14} label={t("settings.env.reveal")} onPress={() => reveal(props.path)} />
      </If>
    </SettingRow>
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
    else if (dropped) {
      finish();
      loadDaemonInfo();
    }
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
  loadDaemonInfo();
  const online = () => localEnvironment()?.connection === "online";
  return (
    <View testID="settings-page-environment">
      <SettingsHeader title={t("settings.page.environment")} description={t("settings.environmentHint")} />
      <View class="pt-6">
        <SettingCard>
          <SettingRow
            title={t("settings.env.thisMac")}
            detail={
              <View class="flex-row items-center gap-1.5">
                <Glyph kind={online() ? "success" : localEnvironment()?.connection === "connecting" ? "spin" : "destructive"} />
                <Txt size="small" tone="3" lines={1} shrink>
                  {source() !== "live"
                    ? t("settings.env.replay")
                    : info()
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
          </SettingRow>
        </SettingCard>
      </View>
      <If when={info()}>
        {(daemon) => (
          <>
            <SettingGroup label={t("settings.group.paths")}>
              <PathRow title={t("settings.env.dataDir")} path={daemon().home} testID="env-path-home" />
              <If when={daemon().settingsPath}>
                <PathRow title={t("settings.env.settingsFile")} path={daemon().settingsPath} />
              </If>
              <PathRow title={t("settings.env.database")} path={daemon().databasePath} />
              <If when={daemon().logPath}>
                <PathRow title={t("settings.env.logs")} path={daemon().logPath} />
              </If>
              <PathRow title={t("settings.env.socket")} path={daemon().socket} reveal={false} />
            </SettingGroup>
            <If when={daemon().shellPath}>
              <SettingGroup label={t("settings.group.shell")}>
                <SettingRow title={t("settings.env.path")} description={t("settings.env.shellPathHint")}>
                  <IconButton icon="copy" size={26} iconSize={14} label={t("settings.env.copy")} onPress={() => copyText(daemon().shellPath)} />
                </SettingRow>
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
        <SettingRow title={t("settings.env.keepAwake")} description={t("settings.env.keepAwakeHint")}>
          <Switch
            testID="setting-keep-awake"
            label={t("settings.env.keepAwake")}
            checked={settings().keepAwake}
            disabled={source() !== "live"}
            onChange={(checked) => persist(saveMaintenance({ keepAwake: checked }))}
          />
        </SettingRow>
      </SettingGroup>
    </View>
  );
}
