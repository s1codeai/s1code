import { signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { activeRoute } from "../../shared/connection";
import type { EnvironmentView } from "../../store/types";
import { Glyph } from "../../ui/Glyph";
import { isNarrow } from "../../ui/layout";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { environmentStatus, isUnlinked, routeNetworkName } from "./presentation";

function RetryCountdown(props: { retryAt?: number | null; attempt: number; stacked?: boolean }) {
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
  return (
    <If when={props.stacked} else={
      <>
        <Txt size="small" tone="4">{t("list.dot")}</Txt>
        <Txt size="small" tone="3" lines={1} shrink tabular>{text()}</Txt>
      </>
    }>
      <Txt size="small" tone="3" tabular>{text()}</Txt>
    </If>
  );
}

export function RemoteStatus(props: { env: EnvironmentView; compact?: boolean; trailing?: JSX.Element }) {
  const status = () => environmentStatus(props.env);
  const text = () => {
    const route = props.compact || props.env.phase !== "connected" ? undefined : activeRoute(props.env);
    return route ? `${status().text} · ${routeNetworkName(route)}` : status().text;
  };
  const retrying = () => props.env.enabled && !isUnlinked(props.env) && props.env.phase !== "connected" &&
    (props.env.retryAt != null || props.env.attempt > 0);
  const clamped = () => props.compact !== true && !isNarrow();
  const loud = () => status().tone === "warning" || status().tone === "destructive";
  const lines = () => {
    if (props.compact) return 2;
    return clamped() ? 1 : undefined;
  };
  const line = () => (
    <>
      <Glyph kind={status().glyph} testID={`env-status-glyph-${status().glyph}`} />
      <Txt size="small" tone={status().tone} lines={lines()} shrink testID={`env-remote-status-${props.env.envId}`}>
        {text()}
      </Txt>
    </>
  );
  return (
    <If when={clamped()} else={
      <View class="min-w-0 gap-0.5">
        <View class="min-w-0 flex-row items-center gap-1">
          {line()}
          <If when={!retrying()}>{props.trailing}</If>
        </View>
        <If when={retrying()}>
          <RetryCountdown retryAt={props.env.retryAt} attempt={props.env.attempt} stacked />
        </If>
      </View>
    }>
      <View class="h-[18px] min-w-0 flex-row items-center gap-1" tooltip={loud() ? <Tip label={text()} wrap placement="top" /> : undefined}>
        {line()}
        <If when={retrying()} else={props.trailing}>
          <RetryCountdown retryAt={props.env.retryAt} attempt={props.env.attempt} />
        </If>
      </View>
    </If>
  );
}
