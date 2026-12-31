import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { failureText } from "../../shared/failures";
import { connectEnvironment } from "../../store/connect";
import type { ConnectEnvironmentView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Glyph } from "../../ui/Glyph";
import { Txt } from "../../ui/Txt";
import { errorStatus } from "../../ui/Status";
import { Row, settingText } from "../settings/rows";
import { ownDeviceName } from "./actions";
import { refreshAccountMachines } from "./accountMachines";
import { relayStatus, type RelayAvailability } from "./map/relayAvailability";

const cloudEntry = (env: ConnectEnvironmentView) => settingText("connect.title", { scope: env.envId, label: env.label });

export function CloudRow(props: { env: ConnectEnvironmentView; availability?: RelayAvailability }) {
  const busy = signal(false);
  const waiting = signal<string | null>(null);
  const error = signal<string | null>(null);
  const add = async () => {
    busy.set(true);
    error.set(null);
    try {
      const result = await connectEnvironment(props.env.envId, ownDeviceName());
      if (result.ok) {
        waiting.set(null);
        refreshAccountMachines();
      } else if (result.code === "approvalPending") waiting.set(result.detail ?? "");
      else error.set(failureText(result.code));
    } catch {
      error.set(failureText(null));
    } finally {
      busy.set(false);
    }
  };
  const relay = () => relayStatus(props.availability);
  const status = () => {
    const code = waiting();
    if (code !== null) return code ? t("connect.awaitingCode", { code }) : t("connect.awaiting");
    return relay().text;
  };
  const problem = () => errorStatus(error() ?? relay().reason);
  return (
    <Row entry={cloudEntry(props.env)} title={props.env.label} testID={`connect-env-${props.env.envId}`} status={problem()}
      detail={
        <If when={!problem()}>
          <View class="h-4.5 min-w-0 flex-row items-center gap-1">
            <Glyph kind={waiting() === null ? relay().glyph : "spin"} />
            <Txt size="small" tone={waiting() === null ? "3" : "warning"} lines={1} shrink testID={`connect-env-status-${props.env.envId}`}>{status()}</Txt>
          </View>
        </If>
      }>
      <Button
        variant="outline"
        label={waiting() === null ? t("connect.add") : t("connect.checkAgain")} labels={[t("connect.add"), t("connect.checkAgain")]}
        busy={busy()}
        disabled={busy()}
        onPress={() => void add()}
        testID={`connect-env-join-${props.env.envId}`}
      />
    </Row>
  );
}
