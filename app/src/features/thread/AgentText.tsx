import { View } from "nsh";
import { Markdown } from "../../ui/Markdown";
import { openLink } from "./open";
import { scopedTestId, ThreadScopeContext } from "./scope";

export function AgentText(props: { itemId: string }) {
  const scope = ThreadScopeContext();
  const value = () => scope.item(props.itemId);
  return (
    <View testID={scopedTestId(scope, `answer-${props.itemId}`)} class="w-full">
      <Markdown text={value()?.text ?? ""} streaming={value()?.status === "running"} onLinkPress={openLink} />
    </View>
  );
}
