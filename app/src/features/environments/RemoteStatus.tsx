import { signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { formatDuration, joinDots } from "../../i18n/format";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { activeRoute } from "../../shared/connection";
import type { EnvironmentView } from "../../store/types";
import { Glyph } from "../../ui/Glyph";
import { isNarrow } from "../../ui/layout";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { environmentStatus, isRetrying, routeNetworkName } from "./presentation";

function retryCountdown(retryAt: () => number | null | undefined) {
  const seconds = () => Math.ceil(((retryAt() ?? Date.now()) - Date.now()) / 1000);
  const remaining = signal(seconds());
  const ticker = pending();
  watch(retryAt, (deadline) => {
    const tick = () => {
      const next = seconds();
      remaining.set(next);
      if (next <= 0) ticker.cancel();
    };
    ticker.cancel();
    tick();
    if (deadline != null && remaining() > 0) ticker.every(1000, tick);
  });
  return () => remaining() > 0 ? t("env.status.retryIn", { duration: formatDuration(remaining() * 1000) }) : undefined;
}

export function RemoteStatus(props: { env: EnvironmentView; hint?: string; trailing?: JSX.Element }) {
  const status = () => environmentStatus(props.env);
  const text = () => {
    const route = props.env.phase === "connected" ? activeRoute(props.env) : undefined;
    return route ? `${status().text} · ${routeNetworkName(route)}` : status().text;
  };
  const retrying = () => isRetrying(props.env);
  const countdown = retryCountdown(() => props.env.retryAt);
  const loud = () => status().tone === "warning" || status().tone === "destructive";
  const trouble = () => status().detail ?? (loud() ? text() : undefined);
  const next = () => retrying() ? [countdown(), props.hint].filter((part) => part !== undefined) : [];
  const tip = () => {
    const label = trouble();
    return label ? <Tip label={label} detail={joinDots(next()) || undefined} placement="top" /> : undefined;
  };
  return (
    <View class="min-w-0" classList={{ "h-4.5 flex-row items-center gap-1": !isNarrow(), "gap-0.5": isNarrow() }} tooltip={tip()}>
      <View class="min-w-0 shrink flex-row items-center gap-1" testID={`env-remote-line-${props.env.envId}`} accessibilityDescription={trouble()}>
        <Glyph kind={status().glyph} testID={`env-status-glyph-${status().glyph}`} />
        <Txt size="small" tone={status().tone} lines={isNarrow() ? undefined : 1} shrink testID={`env-remote-status-${props.env.envId}`}>
          {text()}
        </Txt>
      </View>
      <If when={!retrying()}>{props.trailing}</If>
    </View>
  );
}
