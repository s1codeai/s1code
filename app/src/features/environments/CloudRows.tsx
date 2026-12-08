import { resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { failureText } from "../../shared/failures";
import { connectEnvironment, listConnectEnvironments } from "../../store/connect";
import { environments } from "../../store/session";
import type { ConnectEnvironmentView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Glyph } from "../../ui/Glyph";
import { Txt } from "../../ui/Txt";
import { Row, settingText } from "../settings/rows";
import { signedIn } from "./accountState";
import { defaultDeviceName } from "./actions";

const revision = signal(0);

export const refreshCloudEnvironments = () => revision.update((value) => value + 1);

export const cloudEntry = (env: ConnectEnvironmentView) => settingText("connect.title", { scope: env.envId, label: env.label });

export function useCloudEnvironments() {
  const list = resource(() => (signedIn() ? revision() : null), (current) => (current === null ? Promise.resolve(null) : listConnectEnvironments()));
  const loaded = () => (list.loading() ? undefined : list() ?? undefined);
  const notAdded = () => {
    const saved = new Set(environments().map((env) => env.envId));
    return (loaded()?.environments ?? []).filter((env) => !env.currentHost && !env.paired && !saved.has(env.envId));
  };
  return { loaded, notAdded };
}

export function CloudRow(props: { env: ConnectEnvironmentView }) {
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
  const status = () => {
    const code = waiting();
    if (code !== null) return code ? t("connect.awaitingCode", { code }) : t("connect.awaiting");
    return t("connect.notAdded");
  };
  return (
    <Row
      entry={cloudEntry(props.env)}
      title={props.env.label}
      testID={`connect-env-${props.env.envId}`}
      detail={
        <>
          <View class="flex-row items-center gap-1.5">
            <Glyph kind={waiting() === null ? "idle" : "spin"} />
            <Txt size="small" tone={waiting() === null ? "3" : "warning"} lines={1} shrink testID={`connect-env-status-${props.env.envId}`}>{status()}</Txt>
          </View>
          <If when={error()}>{(message) => <Txt size="small" tone="destructive">{message()}</Txt>}</If>
        </>
      }
    >
      <Button
        variant="outline"
        label={waiting() === null ? t("connect.add") : t("connect.checkAgain")}
        busy={busy()}
        disabled={busy()}
        onPress={() => void add()}
        testID={`connect-env-join-${props.env.envId}`}
      />
    </Row>
  );
}
