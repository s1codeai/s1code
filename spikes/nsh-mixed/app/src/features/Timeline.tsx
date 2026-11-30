import { cleanup, computed, List, Text, View, type ListRef } from "nsh";
import { TextView } from "nsh/base";
import { Timeline } from "s1-spike-native";
import { bindList, loadOlder, measurePosition, streamInfo, streamText, timelineState } from "../store/spike";

function LiveReply() {
  return (
    <View testID="live-reply">
      <TextView
        markdown={streamText()}
        options={{ streaming: streamInfo().running }}
        class="text-[15px] leading-6 text-text-1"
        classes={{
          codeBlock: "rounded-(--radius-box) border border-line-1 bg-surface-1",
          codeBlockCode: "p-3 text-[12px] leading-[19px]",
          table: "rounded-(--radius-box) border border-line-1",
          tableHead: "bg-surface-1",
          tableCell: "px-3 py-1.5 border-t border-line-1",
        }}
        streamingCaret={streamInfo().running ? <View class="ml-0.5 h-4 w-2 rounded-sm bg-text-3 animate-pulse" /> : undefined}
      />
    </View>
  );
}

function Row(props: { id: number }) {
  const row = computed(() => Timeline.row(props.id));
  return (
    <View testID={`row-${props.id}`} class="px-6 py-1.5">
      <If when={row().live}>
        <LiveReply />
      </If>
      <If when={row().kind === "user" && !row().live}>
        <View class="self-end max-w-[75%] rounded-(--radius-input) bg-surface-2 px-3.5 py-2">
          <Text class="text-[15px] leading-6 text-text-1">{row().text}</Text>
        </View>
      </If>
      <If when={row().kind === "step"}>
        <Text class="line-clamp-1 text-[13px] leading-[18px] text-text-3">
          {row().text}
        </Text>
      </If>
      <If when={row().kind === "agent" && !row().live}>
        <Text class="text-[15px] leading-6 text-text-1">{row().text}</Text>
      </If>
    </View>
  );
}

export function TimelinePane() {
  let list: ListRef | undefined;
  const timer = setInterval(async () => {
    if (!streamInfo().running) return;
    const position = await measurePosition();
    if (position) console.log(`[spike] pos index=${position.index} offset=${position.offset.toFixed(1)}`);
  }, 1000);
  cleanup(() => clearInterval(timer));
  return (
    <List
      ref={(ref: ListRef) => {
        list = ref;
        bindList(ref);
      }}
      testID="timeline"
      each={timelineState().ids}
      keyExtractor={(id) => String(id)}
      alignment="bottom"
      estimatedItemSize={56}
      onLoadMoreAtStart={() => loadOlder("edge")}
      loadMoreAtStartThreshold={0.5}
      contentClass="py-4"
      class="flex-1"
    >
      {(id) => <Row id={id()} />}
    </List>
  );
}
