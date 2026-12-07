import { View } from "nsh";
import { t } from "nsh/i18n";
import { retry } from "../features/environments/actions";
import { environmentOf, isOnline, LOCAL } from "../store/session";
import { Button } from "../ui/Button";
import { Txt } from "../ui/Txt";
import { connectionDetail } from "./connection";
import { environmentName } from "./names";

export function EnvironmentNotice(props: { envId: string; testID?: string }) {
  const env = () => environmentOf(props.envId);
  const retryable = () => {
    const connection = env()?.connection;
    return props.envId !== LOCAL && connection !== undefined && connection !== "connecting" && connection !== "online";
  };
  return (
    <If when={!isOnline(props.envId)}>
      <View testID={props.testID} class="flex-row flex-wrap items-center gap-2">
        <Txt tone="warning" shrink>
          {t("env.notice", { name: environmentName(env(), props.envId), state: connectionDetail(env()) })}
        </Txt>
        <If when={retryable() ? env() : undefined}>
          {(current) => <Button label={t("remote.retry")} variant="outline" onPress={() => retry(current())} testID={props.testID ? `${props.testID}-retry` : undefined} />}
        </If>
      </View>
    </If>
  );
}
