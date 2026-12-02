import { View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { currentThread, localEnvironment, type Connection, type EnvironmentView, type OfflineReason, type Transport } from "../../store/client";
import { Glyph } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import { Menu, MenuItem, MenuNote, MenuSeparator, MenuTrigger } from "../../ui/Menu";
import { Txt } from "../../ui/Txt";
import { copyText, reveal } from "../shell/feedback";
import { environmentName, shortPath } from "../shell/names";
import { ContextRing } from "./ContextRing";

const transportNames: Record<Transport, () => string> = {
  local: () => t("transport.local"),
};

const offlineTexts: Record<OfflineReason, (env: EnvironmentView) => string> = {
  daemonMissing: () => t("connection.daemonMissing"),
  daemonStartFailed: () => t("connection.daemonStartFailed"),
  daemonStartTimeout: () => t("connection.daemonStartFailed"),
  rejected: (env) => (env.rejection === "protocolMismatch" ? t("connection.protocolMismatch") : t("connection.offline")),
  daemonUnreachable: () => t("connection.offline"),
  disconnected: () => t("connection.offline"),
};

const connectionDetails: Record<Connection, (env: EnvironmentView) => string> = {
  connecting: () => t("connection.connecting"),
  offline: (env) => (env.error ? offlineTexts[env.error](env) : t("connection.offline")),
  online: (env) => transportNames[env.transport](),
};

export function connectionDetail(env: EnvironmentView | undefined): string {
  return env ? connectionDetails[env.connection](env) : t("transport.local");
}

const connectionGlyphs: Record<Connection, "success" | "warning" | "spin"> = {
  online: "success",
  offline: "warning",
  connecting: "spin",
};

function connectionGlyph(env: EnvironmentView | undefined): "success" | "warning" | "spin" {
  return env ? connectionGlyphs[env.connection] : "spin";
}

function EnvTrigger(props: { project?: string; testID: string }) {
  const env = () => localEnvironment();
  const online = () => env()?.connection === "online";
  return (
    <MenuTrigger
      variant="inline"
      testID={props.testID}
      leading={
        <If when={online()} else={<Glyph kind={connectionGlyph(env())} testID="connection-glyph" />}>
          <Icon name="laptop" size={14} tone="2" />
        </If>
      }
      label={props.project ? t("envbar.location", { env: environmentName(env()), project: props.project }) : environmentName(env())}
      detail={online() ? undefined : connectionDetail(env())}
      detailTone="warning"
      detailTestID="connection-detail"
    />
  );
}

export function EnvMenu(props: { root?: string; project?: string; testID: string; placement?: "top" | "bottom" }) {
  const env = () => localEnvironment();
  return (
    <Menu label={t("envbar.runOn")} align="start" placement={props.placement ?? "top"} trigger={<EnvTrigger project={props.project} testID={props.testID} />}>
      <MenuNote text={t("envbar.runOn")} />
      <MenuItem
        checkable
        checked
        leading={<Icon name="laptop" size={14} tone="2" />}
        label={environmentName(env())}
        description={connectionDetail(env())}
      />
      <If when={props.root}>
        {(root) => (
          <>
            <MenuSeparator />
            <MenuNote text={shortPath(root())} />
            <MenuItem icon="external" label={t("settings.workspace.reveal")} onSelect={() => reveal(root())} />
            <MenuItem icon="copy" label={t("workspace.copyPath")} onSelect={() => copyText(root())} />
          </>
        )}
      </If>
    </Menu>
  );
}

export function EnvBar(props: { root?: string; project?: string }) {
  return (
    <View testID="status-line" class="h-6 flex-row items-center gap-2 px-[9px]">
      <EnvMenu root={props.root} project={props.project} testID="env-menu" />
      <View class="flex-1" />
      <If when={currentThread()?.gitStatus}>
        {(git) => (
          <Txt tone="3" size="small" lines={1} shrink testID="git-status">
            {t("envbar.gitStatus", {
              branch: git().branch || t("envbar.detached"),
              status: git().dirtyFiles === 0 ? t("envbar.gitClean") : tn("envbar.gitDirty", git().dirtyFiles),
            })}
          </Txt>
        )}
      </If>
      <ContextRing />
    </View>
  );
}
