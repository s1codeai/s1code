import { View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { Txt } from "../../ui/Txt";

export function TunnelUsage(props: { used: number; limit: number; children?: JSX.Element }) {
  const full = () => props.limit > 0 && props.used >= props.limit;
  const slots = () => Array.from({ length: props.limit }, (_, index) => index);
  const used = () => (full() ? "bg-warning" : "bg-fg-3");
  const fill = (index: number) => (index < props.used ? used() : "bg-surface-3");
  return (
    <View class="gap-1" testID="connect-tunnel-usage">
      <View class="flex-row items-center gap-2">
        <Txt size="small" tone={full() ? "warning" : "3"} grow testID="connect-tunnel-usage-text">
          {props.limit > 0 ? t("connect.tunnels.usage", { used: props.used, limit: props.limit }) : ""}
        </Txt>
        {props.children}
      </View>
      <View class="h-1.5 flex-row gap-0.5">
        <Each of={slots()} key={(index) => index}>
          {(index) => <View class={`h-1.5 flex-1 rounded-full ${fill(index())}`} />}
        </Each>
      </View>
    </View>
  );
}
