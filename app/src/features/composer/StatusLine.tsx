import { View } from "nsh";
import { t } from "nsh/i18n";
import { currentThread, localEnvironment, projectOf, type EnvironmentView } from "../../store/client";
import { Glyph } from "../../ui/Glyph";
import { isNarrow } from "../../ui/layout";
import { Txt } from "../../ui/Txt";
import { environmentName } from "../sidebar/Sidebar";

function transportName(transport: string | undefined): string {
  switch (transport) {
    case "tailscale":
      return t("transport.tailscale");
    case "relay":
      return t("transport.relay");
    default:
      return t("transport.local");
  }
}

function offlineReason(code: string | null | undefined): string {
  switch (code) {
    case "daemon_missing":
      return t("connection.daemonMissing");
    case "daemon_start_failed":
    case "daemon_start_timeout":
      return t("connection.daemonStartFailed");
    case "protocol_mismatch":
      return t("connection.protocolMismatch");
    default:
      return t("connection.offline");
  }
}

function detail(env: EnvironmentView | undefined, root: string | undefined): string {
  if (env?.connection === "connecting") return t("connection.connecting");
  if (env?.connection === "offline") return offlineReason(env.error);
  const transport = transportName(env?.transport);
  return root ? t("status.location", { path: root, transport }) : transport;
}

export function StatusLine() {
  const env = () => localEnvironment();
  const root = () => projectOf(currentThread())?.workspaceRoot;
  const glyph = () => {
    switch (env()?.connection) {
      case "online":
        return "success";
      case "offline":
        return "warning";
      default:
        return "spin";
    }
  };
  return (
    <View testID="status-line" class="min-h-[18px] flex-row items-center gap-2 px-2.5">
      <Glyph kind={glyph()} testID="connection-glyph" />
      <Txt size="small" tone="3" shrink lines={1}>
        {environmentName(env())}
      </Txt>
      <If when={!isNarrow() || env()?.connection !== "online"}>
        <Txt size="small" tone="4" lines={1} grow testID="connection-detail">
          {detail(env(), root())}
        </Txt>
      </If>
    </View>
  );
}
