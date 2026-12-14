import { View } from "nsh";
import { LOCAL, rootOf } from "../../store/session";
import { Markdown, type MarkdownTag } from "../../ui/Markdown";
import { Mention } from "../../ui/Mention";
import { fileTarget, LINK_TAG, tagInternalLinks, threadTarget } from "./links";
import { Footer, turnHover } from "./Footer";
import { threadImageResolver } from "./images";
import { openLink } from "./open";
import { safeDecode } from "./paths";
import { fileHint, threadHint } from "./references";
import type { TurnFooter } from "./rows";
import { scopedTestId, ThreadScopeContext } from "./scope";

export function LinkReference(props: { node: MarkdownTag; root: string | undefined; envId: string; size?: "body" | "small" }) {
  const url = () => safeDecode(props.node.attributes?.href ?? "");
  const label = () => props.node.text ?? "";
  const thread = () => threadTarget(url(), props.envId);
  const file = () => (thread() ? null : fileTarget(url(), props.root));
  const hint = () => {
    const target = thread();
    if (target) return threadHint(target, label());
    const path = file();
    return path ? fileHint(path.path, path.line) : undefined;
  };
  return (
    <Mention
      kind={thread() ? "thread" : "file"}
      label={label()}
      place="message"
      size={props.size}
      copyText={label()}
      hint={hint()}
      onPress={() => openLink(url())}
    />
  );
}

export function AgentText(props: { itemId: string; footer?: TurnFooter }) {
  const scope = ThreadScopeContext();
  const value = () => scope.item(props.itemId);
  const root = () => rootOf(scope.thread());
  return (
    <View testID={scopedTestId(scope, "answer-row")} class="w-full gap-1" {...turnHover(scope, () => value()?.turnId)}>
      <View testID={scopedTestId(scope, `answer-${props.itemId}`)} class="w-full">
        <Markdown
          text={tagInternalLinks(value()?.text ?? "", root())}
          streaming={value()?.status === "running"}
          onLinkPress={openLink}
          tags={[LINK_TAG]}
          resolveImage={threadImageResolver(scope.envId(), scope.threadId())}
          renderTag={(node) => <LinkReference node={node} root={root()} envId={scope.thread()?.envId ?? LOCAL} />}
        />
      </View>
      <If when={props.footer}>
        {(footer) => <Footer itemId={footer().itemId} endedAt={footer().endedAt} />}
      </If>
    </View>
  );
}
