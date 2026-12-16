import { t } from "nsh/i18n";
import { retry } from "../features/environments/actions";
import { canSend, environmentOf, isInterrupted, LOCAL } from "../store/session";
import { Button } from "../ui/Button";
import { Notice, NoticeSlot } from "../ui/Notice";
import { connectionDetail } from "./connection";
import { environmentName } from "./names";

const clause = (text: string) => text.replace(/[.。…]+$/, "");

export function EnvironmentNotice(props: { envId?: string; identity?: unknown; testID?: string }) {
  const env = () => (props.envId ? environmentOf(props.envId) : undefined);
  const remote = () => (props.envId !== LOCAL && env()?.connection !== undefined ? env() : undefined);
  const connecting = () => env()?.connection === "connecting";
  const text = () => {
    if (!props.envId || !isInterrupted(props.envId)) return undefined;
    const words = { name: environmentName(env(), props.envId), state: clause(connectionDetail(env())) };
    return canSend(props.envId) ? t("env.noticeSending", words) : t("env.notice", words);
  };
  return (
    <NoticeSlot when={text()} identity={props.identity}>
      {(label) => (
        <Notice
          glyph="warning"
          title={label()}
          tip
          testID={props.testID}
          actions={remote() ? (
            <Button
              label={t("remote.retry")}
              busy={connecting()}
              disabled={connecting()}
              onPress={() => {
                const current = remote();
                if (current) retry(current);
              }}
              testID={props.testID ? `${props.testID}-retry` : undefined}
            />
          ) : undefined}
        />
      )}
    </NoticeSlot>
  );
}
