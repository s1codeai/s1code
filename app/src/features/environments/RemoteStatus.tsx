import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { activeRoute } from "../../shared/connection";
import type { EnvironmentView } from "../../store/types";
import { Glyph } from "../../ui/Glyph";
import { Txt } from "../../ui/Txt";
import { environmentStatus, isUnlinked, routeNetworkName } from "./presentation";

function RetryCountdown(props: { retryAt?: number | null; attempt: number }) {
  const seconds = () => Math.ceil(((props.retryAt ?? Date.now()) - Date.now()) / 1000);
  const remaining = signal(seconds());
  const ticker = pending();
  watch(() => props.retryAt, (deadline) => {
    const tick = () => {
      const next = seconds();
      remaining.set(next);
      if (next <= 0) ticker.cancel();
    };
    ticker.cancel();
    tick();
    if (deadline != null && remaining() > 0) ticker.every(1000, tick);
  });
  const countdown = () => remaining() > 0 ? t("env.status.retryIn", { seconds: remaining() }) : t("env.status.retrying");
  const text = () => [
    props.retryAt == null ? null : countdown(),
    props.attempt > 0 ? t("env.status.attempt", { attempt: props.attempt }) : null,
  ].filter((part) => part !== null).join(" · ");
  return <Txt size="small" tone="3" tabular>{text()}</Txt>;
}

export function RemoteStatus(props: { env: EnvironmentView; compact?: boolean }) {
  const status = () => environmentStatus(props.env);
  const text = () => {
    const route = props.compact || props.env.phase !== "connected" ? undefined : activeRoute(props.env);
    return route ? `${status().text} · ${routeNetworkName(route)}` : status().text;
  };
  const retrying = () => props.env.enabled && !isUnlinked(props.env) && props.env.phase !== "connected" &&
    (props.env.retryAt != null || props.env.attempt > 0);
  return (
    <View class="min-w-0 gap-0.5">
      <View class="min-w-0 flex-row items-center gap-1">
        <Glyph kind={status().glyph} testID={`env-status-glyph-${status().glyph}`} />
        <Txt size="small" tone={status().tone} lines={props.compact ? 2 : undefined} shrink testID={`env-remote-status-${props.env.envId}`}>
          {text()}
        </Txt>
      </View>
      <If when={retrying()}>
        <RetryCountdown retryAt={props.env.retryAt} attempt={props.env.attempt} />
      </If>
    </View>
  );
}
