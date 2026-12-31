import { View } from "nsh";
import { t } from "nsh/i18n";
import { corner } from "../../ui/control";
import { classes } from "../../ui/styles";
import { Skeleton, SkeletonBar } from "../../ui/Skeleton";

const turns = [
  { asked: "w-2/5", lines: [92, 84, 47] },
  { asked: "w-1/4", lines: [88, 95, 71, 33] },
  { asked: "w-1/3", lines: [90, 62] },
];

export function ChatSkeleton(props: { class?: string; testID?: string }) {
  return (
    <Skeleton testID={props.testID} label={t("thread.loading")} class={classes("gap-7 overflow-hidden", props.class)}>
      <Each of={turns} key={(turn) => turn.asked}>
        {(turn) => (
          <View class="gap-6">
            <View class={`h-10 self-end bg-surface-2 ${corner.bubble} ${turn().asked}`} />
            <View class="gap-3">
              <Each of={turn().lines} key={(width) => width}>
                {(width) => <View style={{ width: `${width()}%` }}><SkeletonBar class="h-2.5 w-full" fill="soft" /></View>}
              </Each>
            </View>
          </View>
        )}
      </Each>
    </Skeleton>
  );
}
