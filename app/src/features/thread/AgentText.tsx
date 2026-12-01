import { View } from "nsh";
import { item } from "../../store/client";
import { Markdown } from "../../ui/Markdown";
import { openLink } from "./open";

export function AgentText(props: { itemId: string }) {
  const value = () => item(props.itemId);
  return (
    <View testID={`answer-${props.itemId}`} class="w-full">
      <Markdown text={value()?.text ?? ""} streaming={value()?.status === "running"} onLinkPress={openLink} />
    </View>
  );
}
