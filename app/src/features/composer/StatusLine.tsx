import { View } from "nsh";
import { t } from "nsh/i18n";
import { currentThread, localEnvironment, projectOf } from "../../store/client";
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

export function StatusLine() {
  const env = () => localEnvironment();
  const root = () => projectOf(currentThread())?.workspaceRoot;
  return (
    <View testID="status-line" class="min-h-[18px] flex-row items-center gap-2 px-2.5">
      <Glyph kind={env()?.connection === "online" ? "success" : "idle"} />
      <Txt size="small" tone="3" shrink lines={1}>
        {environmentName(env())}
      </Txt>
      <If when={!isNarrow()}>
        <Txt size="small" tone="4" lines={1} grow>
          {root() ? t("status.location", { path: root(), transport: transportName(env()?.transport) }) : transportName(env()?.transport)}
        </Txt>
      </If>
    </View>
  );
}
