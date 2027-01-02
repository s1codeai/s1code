import { View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { reportAsync } from "../../shared/feedback";
import { followingOpen, openFollowing } from "../../shared/projectPanel";
import { isOnline } from "../../store/session";
import type { MemoryEntryView, ThreadView } from "../../store/types";
import { forgetMemory, supportsPostSources, switchTopic, workstreamBook } from "../../store/workstreams";
import { ChoicePill } from "../../ui/Chip";
import { Icon } from "../../ui/Icon";
import { FloatingIconButton, MicroButton } from "../../ui/IconButton";
import { Popover } from "../../ui/Popover";
import { Pressable } from "../../ui/Pressable";
import { rowShell } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { subjectName } from "./subjects";
import { startTalk } from "./talk";
import { blockedText, outsideBlock } from "./watch";

function Learned(props: { project: ThreadView; entry: MemoryEntryView }) {
  return (
    <View class={`min-h-8 gap-2 pl-2.5 pr-1 ${rowShell}`} testID="following-learned">
      <View class="min-w-0 flex-1 py-1"><Txt>{props.entry.text}</Txt></View>
      <Txt size="small" tone="3" lines={1}>{props.entry.told ? t("following.told") : tn("following.votes", props.entry.evidence.length)}</Txt>
      <MicroButton icon="close" label={t("following.forget")} disabled={!isOnline(props.project.envId)} testID="following-forget" onPress={() => void reportAsync(forgetMemory(props.project, props.entry.text))} />
    </View>
  );
}

function Panel(props: { project: ThreadView }) {
  const book = workstreamBook(() => props.project);
  const learned = () => book().entries.filter((entry) => entry.by === "votes");
  const blocked = () => outsideBlock(book().watches);
  const tell = () => {
    openFollowing(props.project, false);
    startTalk(props.project, "watch");
  };
  return (
    <View class="px-1.5 pb-1.5 pt-3" testID="project-following">
      <If when={supportsPostSources(props.project.envId)}>
        <View class="px-2.5"><Txt weight="semibold">{t("following.outside")}</Txt></View>
        <View class="flex-row flex-wrap gap-1.5 px-2 pb-4 pt-2" role="group" accessibilityLabel={t("following.outside")}>
          <Each of={book().subjects} key={(subject) => subject.topic}>
            {(subject) => <ChoicePill on={subject().on} label={subjectName(subject())} disabled={!isOnline(props.project.envId)} testID={`following-topic-${subject().topic}`}
              onPress={() => void reportAsync(switchTopic(props.project, subject().topic, !subject().on))} />}
          </Each>
          <If when={blocked()}>{(block) => <View class="w-full"><Txt size="small" tone="warning" testID="following-blocked">{blockedText(block())}</Txt></View>}</If>
        </View>
      </If>
      <View class="px-2.5 pb-1"><Txt weight="semibold">{t("following.learned")}</Txt></View>
      <Each of={learned()} key={(entry) => entry.text}>{(entry) => <Learned project={props.project} entry={entry()} />}</Each>
      <If when={learned().length === 0}><View class="px-2.5 pb-1"><Txt size="small" tone="3" testID="following-none">{t("following.none")}</Txt></View></If>
      <View class="pt-1.5">
        <Pressable shape="option" label={t("following.tell")} testID="following-tell" onPress={tell}>
          <Icon name="chat" tone="3" />
          <Txt grow>{t("following.tell")}</Txt>
        </Pressable>
      </View>
    </View>
  );
}

export function FollowingButton(props: { project: ThreadView }) {
  const open = () => followingOpen(props.project);
  return (
    <Popover open={open()} size="wide" picker onOpenChange={(next) => openFollowing(props.project, next)}
      trigger={<FloatingIconButton icon="preferences" label={t("watch.title")} opensPopup turned={open()} testID="feed-following" />}>
      <If when={open()}><Panel project={props.project} /></If>
    </Popover>
  );
}
