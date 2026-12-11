import { View } from "nsh";
import { t } from "nsh/i18n";
import { retry } from "../features/environments/actions";
import { environmentOf, isOnline, LOCAL } from "../store/session";
import { Button } from "../ui/Button";
import { isNarrow } from "../ui/layout";
import { Tip } from "../ui/Tip";
import { Txt } from "../ui/Txt";
import { connectionDetail } from "./connection";
import { environmentName } from "./names";

export function EnvironmentNotice(props: { envId: string; testID?: string }) {
  const env = () => environmentOf(props.envId);
  const remote = () => (props.envId !== LOCAL && env()?.connection !== undefined ? env() : undefined);
  const connecting = () => env()?.connection === "connecting";
  const text = () => t("env.notice", { name: environmentName(env(), props.envId), state: connectionDetail(env()) });
  return (
    <If when={!isOnline(props.envId)}>
      <View testID={props.testID} class="min-w-0 flex-row items-center gap-2" classList={{ "flex-wrap": isNarrow() }}>
        <View class="min-w-0 flex-1" tooltip={isNarrow() ? undefined : <Tip label={text()} wrap placement="top" />}>
          <Txt tone="warning" lines={isNarrow() ? undefined : 1} shrink>{text()}</Txt>
        </View>
        <If when={remote()}>
          {(current) => (
            <Button
              label={t("remote.retry")}
              variant="outline"
              busy={connecting()}
              disabled={connecting()}
              onPress={() => retry(current())}
              testID={props.testID ? `${props.testID}-retry` : undefined}
            />
          )}
        </If>
      </View>
    </If>
  );
}
