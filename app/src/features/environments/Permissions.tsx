import { View } from "nsh";
import { t } from "nsh/i18n";
import type { AccessLevel, EnvironmentView } from "../../store/types";
import { SettingRow } from "../../ui/Setting";
import { Txt } from "../../ui/Txt";
import { SettingDisclosure } from "../settings/SettingDisclosure";

export const accessNames: Record<AccessLevel, () => string> = {
  readOnly: () => t("sharing.access.readOnly"),
  standard: () => t("sharing.access.standard"),
  custom: () => t("sharing.access.custom"),
};

export function ConnectionPermissions(props: { env: EnvironmentView }) {
  const access = () => {
    const grants = props.env.permissions;
    return grants?.level ? { ...grants, level: grants.level } : null;
  };
  return (
    <If when={access()} else={
      <SettingRow dense title={t("remote.permissions")}
        description={props.env.connection === "online" ? t("remote.permissionsUnknown") : t("remote.permissionsOffline")} />
    }>
      {(grants) => (
        <SettingDisclosure title={t("remote.permissions")} detail={accessNames[grants().level]()} showDetailWhenOpen testID={`env-permissions-${props.env.envId}`}>
          <View class="gap-1.5 px-3 pt-1.5 pb-3">
            <Permission label={t("sharing.scope.filesRead")} allowed={grants().filesRead} />
            <Permission label={t("remote.runChats")} allowed={grants().operate} />
            <Permission label={t("browser.portForwarding")} allowed={grants().previewForward} />
            <Permission label={t("browser.accessGroup")} allowed={grants().browser} />
            <Permission label={t("remote.runTerminal")} allowed={grants().terminalOperate} />
            <Permission label={t("remote.viewUsage")} allowed={grants().diagnostics} />
            <Permission label={t("remote.writeSettings")} allowed={grants().settingsWrite} />
            <Permission label={t("remote.manageProviders")} allowed={grants().providersManage} />
            <Permission label={t("remote.writeSource")} allowed={props.env.sourceControlWrite} />
            <Permission label={t("sharing.scope.maintain")} allowed={grants().maintain} />
            <Permission label={t("sharing.scope.relayRead")} allowed={grants().relayRead} />
            <Permission label={t("sharing.scope.accessRead")} allowed={grants().accessRead} />
            <Permission label={t("remote.manageDevices")} allowed={grants().accessWrite} />
          </View>
        </SettingDisclosure>
      )}
    </If>
  );
}

function Permission(props: { label: string; allowed: boolean }) {
  return (
    <View class="flex-row items-center gap-2">
      <Txt grow size="small" tone="2">{props.label}</Txt>
      <Txt size="small" tone={props.allowed ? "2" : "3"}>{props.allowed ? t("remote.allowed") : t("remote.notGranted")}</Txt>
    </View>
  );
}
