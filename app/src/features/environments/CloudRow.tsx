import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { failureText } from "../../shared/failures";
import { connectEnvironment } from "../../store/connect";
import type { ConnectEnvironmentView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Glyph } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { Row } from "../settings/rows";
import { defaultDeviceName } from "./actions";
import { cloudEntry, refreshCloudEnvironments } from "./CloudRows";
import { relayStatus, type RelayAvailability } from "./map/relayAvailability";

export function CloudRow(props: { env: ConnectEnvironmentView; availability?: RelayAvailability; select?: () => void; selected?: boolean }) {
  const busy = signal(false);
  const waiting = signal<string | null>(null);
  const error = signal<string | null>(null);
  const add = async () => {
    busy.set(true);
    error.set(null);
    try {
      const result = await connectEnvironment(props.env.envId, defaultDeviceName());
      if (result.ok) {
        waiting.set(null);
        refreshCloudEnvironments();
      } else if (result.code === "approvalPending") waiting.set(result.detail ?? "");
      else error.set(failureText(result.code));
    } catch {
      error.set(failureText(null));
    } finally {
      busy.set(false);
    }
  };
  const relay = () => relayStatus(props.availability, !props.select);
  const status = () => {
    const code = waiting();
    if (code !== null) return code ? t("connect.awaitingCode", { code }) : t("connect.awaiting");
    return relay().text;
  };
  const detail = () => (
    <View class="min-w-0">
      <View class="min-w-0 flex-row items-center gap-1">
        <Glyph kind={waiting() === null ? relay().glyph : "spin"} />
        <Txt size="small" tone={waiting() === null ? "3" : "warning"} lines={props.select ? 2 : undefined} shrink testID={`connect-env-status-${props.env.envId}`}>{status()}</Txt>
      </View>
      <If when={error() ?? relay().reason}>
        {(message) => <Txt size="small" tone="destructive" lines={props.select ? 1 : undefined} shrink>{message()}</Txt>}
      </If>
    </View>
  );
  const action = () => (
    <Button
      variant="outline"
      label={waiting() === null ? t("connect.add") : t("connect.checkAgain")}
      busy={busy()}
      disabled={busy()}
      onPress={() => void add()}
      testID={`connect-env-join-${props.env.envId}`}
    />
  );
  return (
    <If when={props.select} else={
      <Row entry={cloudEntry(props.env)} title={props.env.label} testID={`connect-env-${props.env.envId}`} detail={detail()}>
        {action()}
      </Row>
    }>
      <View class="h-full min-w-0 flex-row items-center gap-1 rounded-lg border border-dashed bg-raised pr-2"
        classList={{ "border-focus": props.selected === true, "border-line-2": !props.selected }}>
        <Pressable
          shape="fill"
          label={props.env.label}
          selected={props.selected}
          testID={`env-map-node-${props.env.envId}`}
          onPress={() => props.select?.()}
        >
          <View class="min-w-0 flex-1 gap-0.5 pl-2.5">
            <View class="min-w-0 flex-row items-center gap-1.5">
              <Icon name="cloud" size={16} tone="3" />
              <Txt lines={1} weight="medium" shrink>{props.env.label}</Txt>
            </View>
            {detail()}
          </View>
        </Pressable>
        {action()}
      </View>
    </If>
  );
}
