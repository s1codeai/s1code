import { createMotion, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { projectAim, reachedProjectAim } from "../../shared/projectPanel";
import { watch } from "../../lib/reactive";
import { nextFrame } from "../../lib/timers";
import type { PostView } from "../../store/types";
import { Clamp } from "../../ui/Clamp";
import { ContextMenu } from "../../ui/Menu";
import { landed, moving, Reveal, Swap } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { pullStep } from "../workbench/pullStep";
import { linkOwner } from "./actions";
import { postBody, postTitle } from "./items";
import { PostActions, PostMenu, type PostProps } from "./PostActions";
import { AroundCard, KindCard, MediaCard, PullCard, type Pull } from "./PostCards";
import { PostFace } from "./PostFace";
import { showProjectPage } from "./viewer";

const BODY_HEIGHT = 66;
const BODY_SLACK = 10;
const shell = "w-full flex-row gap-3 border-b border-line-1 px-4 pt-3.5";

function Lesson(props: PostProps & { lesson: NonNullable<PostView["lesson"]> }) {
  return (
    <View class="items-start pb-1">
      <Pressable shape="line" label={t("feed.openLesson")} testID={`feed-lesson-${props.post.postId}`}
        onPress={() => showProjectPage(props.project, { kind: "memory", text: props.lesson.text, shown: "learned" })}>
        <Txt size="small" tone="3">{props.lesson.told ? t("feed.lessonTold", { text: props.lesson.text }) : t("feed.lesson", { text: props.lesson.text })}</Txt>
      </Pressable>
    </View>
  );
}

function LessonLine(props: PostProps) {
  return (
    <Reveal animate open={props.post.learning || !!props.post.lesson} content={
      <Swap value={props.post.learning}>
        <If when={props.post.learning} else={<If when={props.post.lesson}>{(lesson) => <Lesson {...props} lesson={lesson()} />}</If>}>
          <View class="flex-row items-center gap-1.5 pb-1" testID={`feed-learning-${props.post.postId}`}><Txt size="small" tone="4">{t("feed.learning")}</Txt></View>
        </If>
      </Swap>
    } />
  );
}

function Shown(props: PostProps & { pull?: Pull }) {
  const card = () => (
    <If when={props.post.card} else={<If when={props.post.around}>{(around) => <AroundCard around={around()} />}</If>}>
      {(shown) => <KindCard project={props.project} post={props.post} card={shown()} />}
    </If>
  );
  return (
    <View class="w-full pt-2.5" testID={`feed-card-${props.post.postId}`}>
      <If when={props.post.files.length > 0} else={<If when={props.pull} else={card()}>{(pull) => <PullCard project={props.project} pull={pull()} />}</If>}>
        <MediaCard {...props} />
      </If>
    </View>
  );
}

function Below(props: PostProps & { pull?: Pull }) {
  const filled = () => props.post.files.length > 0 || !!props.pull || !!props.post.card || !!props.post.around;
  return (
    <>
      <If when={filled()}><Shown {...props} /></If>
      <PostActions {...props} pull={props.pull?.step} />
      <LessonLine {...props} />
    </>
  );
}

function WithPull(props: PostProps & Omit<Pull, "step">) {
  const step = pullStep({ get thread() { return props.chat; }, get pr() { return props.pr; } });
  return <Below project={props.project} feed={props.feed} post={props.post} pull={{ get chat() { return props.chat; }, get pr() { return props.pr; }, step }} />;
}

export function PostCard(props: PostProps) {
  const id = () => props.post.postId;
  const pull = () => {
    const url = props.post.pullRequest;
    if (!url) return undefined;
    const chat = linkOwner(props.project, url);
    const pr = chat.pullRequests.find((link) => link.url === url);
    return pr && { chat, pr };
  };
  const title = () => {
    const event = props.post.event;
    const over = event?.taskId && !props.feed.stuck(event.taskId);
    return over ? t("feed.event.unstuck", { title: event.name }) : postTitle(props.post);
  };
  let view: ViewRef | undefined;
  const motion = createMotion();
  watch(() => projectAim(props.project) === id(), (aimed) => {
    if (!aimed) return;
    nextFrame(() => {
      reachedProjectAim();
      view?.reveal({ vertical: "center" });
      if (moving()) void motion.play(landed);
    });
  });
  const face = () => (
    <View ref={(target) => { view = target; }} testID={`feed-post-${id()}`} class={`${shell} pb-1.5`} style={motion.style}>
      <PostFace project={props.project} post={props.post} />
      <View class="min-w-0 flex-1">
        <Txt size="step" weight="semibold" testID={`feed-post-${id()}-title`}>{title()}</Txt>
        <If when={postBody(props.post)}>{(body) => <Clamp limit={BODY_HEIGHT} slack={BODY_SLACK} identity={id()} testID="feed-read-on"><Txt size="step" tone="2">{body()}</Txt></Clamp>}</If>
        <If when={pull()} else={<Below {...props} />}>{(link) => <WithPull {...props} chat={link().chat} pr={link().pr} />}</If>
      </View>
    </View>
  );
  return <ContextMenu area trigger={face()}><PostMenu project={props.project} post={props.post} /></ContextMenu>;
}
