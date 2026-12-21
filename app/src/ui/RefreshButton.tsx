import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge } from "../i18n/format";
import { watch } from "../lib/reactive";
import { pending } from "../lib/timers";
import { IconButton } from "./IconButton";
import { Txt } from "./Txt";

export type Freshness = {
  refreshing: boolean;
  staleSince?: number | null;
  offline?: boolean;
};

const minute = 60_000;

function staleText(since: number, now: number) {
  return now - since < minute ? t("refresh.failed") : t("refresh.updated", { age: formatAge(since, now, "ago") });
}

export function RefreshButton(props: Freshness & { label?: string; disabled?: boolean; testID?: string; onPress: () => void }) {
  const now = signal(Date.now());
  const clock = pending();
  const since = computed(() => props.offline ? null : props.staleSince ?? null);
  watch(since, (value) => {
    if (value === null) return;
    now.set(Date.now());
    clock.every(minute / 2, () => now.set(Date.now()));
    return clock.cancel;
  });
  const note = () => {
    if (props.offline) return t("refresh.offline");
    const value = since();
    return value === null ? undefined : staleText(value, now());
  };
  return (
    <View class="min-w-0 shrink flex-row items-center gap-1">
      <If when={note()}>
        {(text) => (
          <Txt testID={props.testID ? `${props.testID}-note` : undefined} size="small" lines={1} shrink
            tone={props.offline ? "3" : "warning"}>{text()}</Txt>
        )}
      </If>
      <IconButton
        icon="refresh"
        label={props.label ?? t("refresh.label")}
        size={24}
        iconSize={14}
        tone={since() !== null ? "warning" : undefined}
        busy={props.refreshing}
        disabled={props.disabled === true || props.offline === true}
        testID={props.testID}
        onPress={() => { if (!props.refreshing) props.onPress(); }}
      />
    </View>
  );
}
