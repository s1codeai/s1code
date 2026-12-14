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
import { isNarrow } from "../../ui/layout";
import { errorStatus, StatusLine } from "../../ui/Status";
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
  const relay = () => relayStatus(props.availability);
  const status = () => {
    const code = waiting();
    if (code !== null) return code ? t("connect.awaitingCode", { code }) : t("connect.awaiting");
    return relay().text;
  };
  const clamped = () => !props.select && !isNarrow();
  const statusLines = () => {
    if (props.select) return 2;
    return clamped() ? 1 : undefined;
  };
  const problem = () => errorStatus(error() ?? relay().reason);
  const summary = () => (
    <>
      <Glyph kind={waiting() === null ? relay().glyph : "spin"} />
      <Txt size="small" tone={waiting() === null ? "3" : "warning"} lines={statusLines()} shrink testID={`connect-env-status-${props.env.envId}`}>{status()}</Txt>
    </>
  );
  const detail = () => (
    <If when={clamped()} else={
      <View class="min-w-0 gap-0.5">
        <View class="min-w-0 flex-row items-center gap-1">{summary()}</View>
        <StatusLine status={problem()} multiline={!props.select} />
      </View>
    }>
      <View class="h-[18px] min-w-0 flex-row items-center gap-1">
        {summary()}
        <If when={problem()}>
          {(line) => (
            <>
              <Txt size="small" tone="4">{t("list.dot")}</Txt>
              <StatusLine status={line()} />
            </>
          )}
        </If>
      </View>
    </If>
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
      <View class="h-full min-w-0 flex-row items-center gap-1 rounded-(--radius-box) border border-dashed bg-raised pr-2"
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
