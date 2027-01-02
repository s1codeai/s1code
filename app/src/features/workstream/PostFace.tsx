import { Image, View, type JSX } from "nsh";
import { agentKind } from "../../shared/models";
import { nearView } from "../../lib/near";
import { sourceResource } from "../../store/assets";
import { threadOf } from "../../store/session";
import type { PostView, PublisherView, ThreadView } from "../../store/types";
import { supportsPostSources } from "../../store/workstreams";
import { AgentLogo, GitHubLogo } from "../../ui/AgentLogo";
import { corner } from "../../ui/control";
import { PickIcon } from "../../ui/PickIcon";
import { Txt } from "../../ui/Txt";

const GITHUB = "https://github.com";

const agents: Record<string, string> = {
  [`${GITHUB}/anthropics`]: "claude",
  "https://anthropic.com": "claude",
  "https://claude.com": "claude",
  "https://claude.ai": "claude",
  [`${GITHUB}/openai`]: "codex",
  "https://openai.com": "codex",
  [`${GITHUB}/google-gemini`]: "gemini",
  [`${GITHUB}/xai-org`]: "grok",
  "https://x.ai": "grok",
  [`${GITHUB}/deepseek-ai`]: "dsh",
  "https://deepseek.com": "dsh",
  [`${GITHUB}/anomalyco`]: "opencode",
  "https://opencode.ai": "opencode",
};

function Tile(props: { label?: string; testID: string; children: JSX.Element }) {
  return (
    <View role="image" accessibilityLabel={props.label} testID={props.testID} class={`relative size-8 shrink-0 items-center justify-center overflow-hidden border border-line-2 bg-raised ${corner.row}`}>
      {props.children}
    </View>
  );
}

function PublisherLogo(props: { project: ThreadView; publisher: PublisherView }) {
  const { near, ref, onLayout } = nearView();
  const logo = sourceResource(() => near() && supportsPostSources(props.project.envId)
    ? { kind: "source", envId: props.project.envId, threadId: props.project.threadId, url: props.publisher.url } : null, "logo");
  const letter = () => (/[\p{L}\p{N}]/u.exec(props.publisher.name)?.[0] ?? "").toUpperCase();
  return (
    <View ref={ref} onLayout={onLayout} class="h-full w-full items-center justify-center">
      <If when={logo.value()} else={<Txt weight="semibold" tone="2" testID="post-face-letter">{letter()}</Txt>}>
        {(asset) => <View class="absolute inset-0 bg-on-material"><Image testID="post-face-logo" src={asset().url} class="h-full w-full object-cover" /></View>}
      </If>
    </View>
  );
}

function Publisher(props: { project: ThreadView; publisher: PublisherView }) {
  const agent = () => agents[props.publisher.url];
  return (
    <If when={props.publisher.url !== GITHUB} else={<GitHubLogo size={18} />}>
      <If when={agent()} else={<PublisherLogo {...props} />}>{(kind) => <AgentLogo kind={kind()} size={18} />}</If>
    </If>
  );
}

export function PostFace(props: { project: ThreadView; post: Pick<PostView, "postId" | "threadId" | "publisher" | "source"> }) {
  const chat = () => props.post.threadId === props.project.threadId ? undefined : threadOf(props.post.threadId, props.project.envId);
  return (
    <Tile testID={`feed-face-${props.post.postId}`} label={props.post.publisher?.name}>
      <If when={props.post.publisher} else={
        <If when={!props.post.source} else={<GitHubLogo size={18} />}>
          <If when={chat()} else={<PickIcon look={props.project.workstream ?? {}} size={18} tone="1" />}>
            {(thread) => <AgentLogo kind={agentKind(thread().agentId, thread().envId)} size={18} />}
          </If>
        </If>
      }>
        {(publisher) => <Publisher project={props.project} publisher={publisher()} />}
      </If>
    </Tile>
  );
}
