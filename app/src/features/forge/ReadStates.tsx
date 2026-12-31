import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { Button } from "../../ui/Button";
import { SkeletonBar, SkeletonIcon } from "../../ui/Skeleton";
import { Txt } from "../../ui/Txt";

export function delayedSkeleton(loading: () => boolean) {
  const timer = pending();
  const shown = signal(false);
  watch(loading, (active) => {
    shown.set(false);
    if (active) timer.after(150, () => shown.set(true));
    return timer.cancel;
  });
  return shown;
}

export function ReadSkeleton(props: { timeline?: boolean; testID?: string }) {
  return <View class="gap-1" testID={props.testID ?? "pr-loading"}>
    <Each of={[36, 52, 45, 61, 38]} key={(width) => width}>
      {(width) => <View class="h-7 flex-row items-center gap-1.5">
        <If when={props.timeline}><SkeletonIcon /></If>
        <View class="h-2" style={{ width: `${width()}%` }}><SkeletonBar class="h-2 w-full" /></View>
      </View>}
    </Each>
  </View>;
}

export function ReadFailure(props: { message: string; canRetry: boolean; retry: () => void; testID?: string }) {
  return <View class="min-h-7 flex-row items-center gap-2" testID={props.testID}>
    <Txt tone="3" size="small" shrink>{props.message}</Txt>
    <If when={props.canRetry}><Button size="small" variant="outline" label={t("forge.retry")} onPress={props.retry} /></If>
  </View>;
}
