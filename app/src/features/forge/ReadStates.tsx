import { View } from "nsh";
import { t } from "nsh/i18n";
import { Button } from "../../ui/Button";
import { Skeleton, SkeletonBar, SkeletonIcon } from "../../ui/Skeleton";
import { Txt } from "../../ui/Txt";

export function ReadSkeleton(props: { timeline?: boolean; testID?: string }) {
  return <Skeleton class="gap-1" testID={props.testID ?? "pr-loading"}>
    <Each of={[36, 52, 45, 61, 38]} key={(width) => width}>
      {(width) => <View class="h-7 flex-row items-center gap-1.5">
        <If when={props.timeline}><SkeletonIcon /></If>
        <View class="h-2" style={{ width: `${width()}%` }}><SkeletonBar class="h-2 w-full" /></View>
      </View>}
    </Each>
  </Skeleton>;
}

export function ReadFailure(props: { message: string; canRetry: boolean; busy: boolean; retry: () => void; testID?: string }) {
  return <View class="min-h-7 flex-row items-center gap-2" testID={props.testID}>
    <Txt tone="3" size="small" shrink>{props.message}</Txt>
    <If when={props.canRetry}><Button size="small" variant="outline" label={t("forge.retry")} busy={props.busy} onPress={props.retry} /></If>
  </View>;
}
