import { View } from "nsh";
import { t } from "nsh/i18n";
import { failureText } from "../../shared/failures";
import type { FailureCode } from "../../store/types";
import { Button } from "../../ui/Button";
import { ControlRow } from "../../ui/ControlRow";
import { errorStatus, type Status } from "../../ui/Status";
import { callout } from "../../ui/styles";
import { Txt } from "../../ui/Txt";

export function TunnelUsage(props: { used: number; limit: number }) {
  const full = () => props.limit > 0 && props.used >= props.limit;
  const slots = () => Array.from({ length: props.limit }, (_, index) => index);
  const used = () => (full() ? "bg-warning" : "bg-fg-3");
  const fill = (index: number) => (index < props.used ? used() : "bg-surface-3");
  return (
    <If when={props.limit > 0}>
      <View class="gap-1" testID="connect-tunnel-usage">
        <View class="h-1.5 flex-row gap-0.5">
          <Each of={slots()} key={(index) => index}>
            {(index) => <View class={`h-1.5 flex-1 rounded-full ${fill(index())}`} />}
          </Each>
        </View>
        <Txt size="small" tone={full() ? "warning" : "3"} testID="connect-tunnel-usage-text">
          {t("connect.tunnels.usage", { used: props.used, limit: props.limit })}
        </Txt>
      </View>
    </If>
  );
}

export type LinkFailure = { code: FailureCode | null };

export function linkFailureStatus(failure: LinkFailure | null, options: { testID: string }): Status | null {
  return failure && failure.code !== "tunnelLimit" ? errorStatus(failureText(failure.code), options) : null;
}

export function TunnelLimitNotice(props: { failure: LinkFailure | null; onManage: () => void }) {
  return (
    <If when={props.failure?.code === "tunnelLimit"}>
      <TunnelLimitAlert onManage={props.onManage} />
    </If>
  );
}

export function TunnelLimitAlert(props: { onManage?: () => void }) {
  return (
    <View class={`gap-1.5 ${callout}`} testID="connect-tunnel-limit">
      <Txt size="small" weight="medium" tone="warning">{t("connect.tunnels.limitTitle")}</Txt>
      <Txt size="small" tone="3">{t("connect.tunnels.limitBody")}</Txt>
      <If when={props.onManage}>
        {(manage) => (
          <ControlRow height={24} place="blockStart">
            <Button label={t("connect.tunnels.manage")} onPress={() => manage()()} testID="connect-tunnel-limit-manage" />
          </ControlRow>
        )}
      </If>
    </View>
  );
}
