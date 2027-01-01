import { computed, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { formatAge, joinDots, tn } from "../../i18n/format";
import { reportAsync } from "../../shared/feedback";
import { isOnline, threadKey } from "../../store/session";
import type { RoutineView, ThreadView, UpstreamWaitView, WatchBlock, WatchKind, WatchOrigin, WatchView } from "../../store/types";
import { lookAtWatch, removeWatch, saveRoutine, switchWatch, workstreamBook } from "../../store/workstreams";
import { GitHubLogo } from "../../ui/AgentLogo";
import { Button } from "../../ui/Button";
import { ControlRow } from "../../ui/ControlRow";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { ContextMenu } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { Switch } from "../../ui/Switch";
import { Txt } from "../../ui/Txt";
import { sidebarNow } from "../sidebar/view";
import { openLink } from "../thread/open";
import { watchItem } from "./items";
import { PaneScroll, Waiting } from "./parts";
import { nextText, scheduleText } from "./routine";
import { renamingRoutine, RoutineItems, RoutineName } from "./RoutineItems";
import { Stage } from "./Stage";
import { startTalk, talkAbout } from "./talk";
import { showProjectPage } from "./viewer";
import { watchTitle } from "./watch";

type WatchLook = { icon: () => JSX.Element; text: (watch: WatchView) => string; every: () => string };

const origins: Record<WatchOrigin, (watch: WatchView) => string> = {
  project: () => "",
  named: (watch) => t("watch.from.named", { place: watch.place ?? "" }),
  found: () => t("watch.from.found"),
  added: () => t("watch.from.added"),
};

const kinds: Record<WatchKind, WatchLook> = {
  findings: { icon: () => <Icon name="zap" tone="3" />, text: () => t("watch.findingsHint"), every: () => "" },
  daily: { icon: () => <Icon name="history" tone="3" />, text: () => t("watch.dailyHint"), every: () => "" },
  repository: {
    icon: () => <GitHubLogo tone="3" />, text: () => t("watch.repositoryHint"), every: () => t("watch.everyHour"),
  },
  upstream: {
    icon: () => <Icon name="tag" tone="3" />, text: (watch) => (watch.waits.length ? tn("watch.waits", watch.waits.length) : t("watch.noWaits")), every: () => t("watch.everyDay"),
  },
  peer: { icon: () => <GitHubLogo tone="3" />, text: (watch) => origins[watch.origin](watch), every: () => t("watch.everyDay") },
};

const blocks: Record<WatchBlock, () => string> = {
  noModel: () => t("watch.blocked.noModel"),
  signIn: () => t("watch.blocked.signIn"),
  unavailable: () => t("watch.blocked.unavailable"),
};

type OutsideGroup = "own" | "dependencies" | "peers" | "added";
const outsideGroups: Record<OutsideGroup, { label: () => string; has: (watch: WatchView) => boolean }> = {
  own: { label: () => t("watch.group.own"), has: (watch) => watch.kind === "repository" },
  dependencies: { label: () => t("watch.group.dependencies"), has: (watch) => watch.kind === "upstream" },
  peers: { label: () => t("watch.group.peers"), has: (watch) => watch.kind === "peer" && watch.origin !== "added" },
  added: { label: () => t("watch.group.added"), has: (watch) => watch.kind === "peer" && watch.origin === "added" },
};
const groupOrder: OutsideGroup[] = ["own", "dependencies", "peers", "added"];

function Group(props: { label: string; note?: string; end?: JSX.Element; children: JSX.Element }) {
  return (
    <View class="pt-4">
      <View class="h-7 flex-row items-center gap-2 px-2">
        <Txt size="small" weight="semibold" tone="2">{props.label}</Txt>
        <Txt size="small" tone="4" lines={1} grow>{props.note ?? ""}</Txt>
        {props.end}
      </View>
      {props.children}
    </View>
  );
}

function Row(props: { icon: JSX.Element; title: string; editor?: JSX.Element; text: string; warned?: boolean; off?: boolean; expanded?: boolean; end?: JSX.Element; testID: string; onPress?: () => void }) {
  const face = () => (
    <View class="min-h-11.5 min-w-0 flex-1 flex-row items-center gap-3 px-2 py-1">
      <View class="size-4 shrink-0 items-center justify-center">{props.icon}</View>
      <View class="min-w-0 flex-1">
        <If when={props.editor} else={<Txt lines={1} tone={props.off ? "3" : "1"}>{props.title}</Txt>}>
          {(editor) => <View class="flex-row">{editor()}</View>}
        </If>
        <Txt size="small" tone={props.warned ? "warning" : "3"} lines={1}>{props.text}</Txt>
      </View>
    </View>
  );
  return (
    <View class="flex-row items-center gap-2 pr-2" testID={props.testID}>
      <View class="min-w-0 flex-1">
        <If when={props.onPress} else={face()}>
          {(press) => <Pressable shape="row" label={props.title} expanded={props.expanded} testID={`${props.testID}-open`} onPress={press()}>{face()}</Pressable>}
        </If>
      </View>
      {props.end}
    </View>
  );
}

function Wait(props: { project: ThreadView; wait: UpstreamWaitView }) {
  const name = () => `${props.wait.repository}#${props.wait.number}`;
  return (
    <View class="min-w-0 flex-row items-center gap-1.5">
      <Icon name={props.wait.fixed ? "check-circle" : "pending"} size={14} tone={props.wait.fixed ? "success" : "4"} />
      <Pressable shape="link" label={name()} opensUrl onPress={() => openLink(`https://github.com/${props.wait.repository}/issues/${props.wait.number}`, undefined, props.project)}>
        <Txt size="small" tone="2" lines={1}>{name()}</Txt>
      </Pressable>
      <Txt size="small" tone="4" lines={1} shrink>{props.wait.place}</Txt>
    </View>
  );
}

function Details(props: { project: ThreadView; watch: WatchView }) {
  const online = () => isOnline(props.project.envId);
  const looked = () => {
    if (props.watch.looking) return t("watch.looking");
    return props.watch.lookedAt == null ? t("watch.notYet") : t("watch.lookedAt", { ago: formatAge(props.watch.lookedAt, sidebarNow(), "ago") });
  };
  const posted = () => joinDots([
    props.watch.posts ? tn("watch.posts", props.watch.posts) : t("watch.noPosts"),
    props.watch.heldBack ? tn("watch.heldBack", props.watch.heldBack) : "",
  ].filter(Boolean));
  return (
    <View class="gap-1 pb-3 pl-9 pr-2" testID={`watch-${props.watch.watchId}-details`}>
      <Txt size="small" tone="3">{joinDots([kinds[props.watch.kind].every(), looked()])}</Txt>
      <Txt size="small" tone="3">{posted()}</Txt>
      <Each of={props.watch.waits} key={(wait) => `${wait.repository}#${wait.number}:${wait.place}`}>{(wait) => <Wait project={props.project} wait={wait()} />}</Each>
      <ControlRow height={28} spacing="buttons" class="pt-1.5">
        <Button variant="outline" label={t("talk.short")} testID="watch-talk" onPress={() => talkAbout(props.project, watchItem(props.watch))} />
        <If when={props.watch.enabled}>
          <Button variant="outline" label={t("watch.lookNow")} busy={props.watch.looking} disabled={!online()} testID="watch-look" onPress={() => void reportAsync(lookAtWatch(props.project, props.watch.watchId))} />
        </If>
        <If when={props.watch.repository}>
          {(repository) => <Button variant="outline" label={t("watch.openRepository")} testID="watch-repository" onPress={() => openLink(`https://github.com/${repository()}`, undefined, props.project)} />}
        </If>
        <If when={props.watch.origin === "added"}>
          <Button variant="outline" label={t("watch.remove")} disabled={!online()} testID="watch-remove" onPress={() => void reportAsync(removeWatch(props.project, props.watch.watchId))} />
        </If>
      </ControlRow>
    </View>
  );
}

function WatchRow(props: { project: ThreadView; watch: WatchView; open: boolean; onToggle?: () => void }) {
  const look = () => kinds[props.watch.kind];
  const blocked = () => (props.watch.enabled ? props.watch.blocked : undefined);
  const why = () => {
    const block = blocked();
    return block ? blocks[block]() : look().text(props.watch);
  };
  return (
    <View>
      <Row testID={`watch-${props.watch.watchId}`} icon={look().icon()} title={watchTitle(props.watch)} text={why()} warned={!!blocked()} off={!props.watch.enabled} expanded={props.open} onPress={props.onToggle}
        end={<Switch checked={props.watch.enabled} label={watchTitle(props.watch)} disabled={!isOnline(props.project.envId)} testID={`watch-switch-${props.watch.watchId}`}
          onChange={(enabled) => void reportAsync(switchWatch(props.project, props.watch.watchId, enabled))} />} />
      <If when={props.open}><Details project={props.project} watch={props.watch} /></If>
    </View>
  );
}

function RoutineRow(props: { project: ThreadView; routine: RoutineView }) {
  const renaming = computed(() => renamingRoutine(props.routine));
  const row = () => (
    <Row testID={`routine-${props.routine.routineId}`} icon={<Icon name="play" tone="3" />} title={props.routine.name} editor={renaming() ? <RoutineName project={props.project} routine={props.routine} /> : undefined} off={!props.routine.enabled}
      text={joinDots([scheduleText(props.routine.schedule), nextText(props.routine, sidebarNow())].filter(Boolean))}
      onPress={renaming() ? undefined : () => showProjectPage(props.project, { kind: "routine", routineId: props.routine.routineId })}
      end={<Switch checked={props.routine.enabled} label={props.routine.name} disabled={!isOnline(props.project.envId)} testID={`routine-switch-${props.routine.routineId}`}
        onChange={(enabled) => void reportAsync(saveRoutine(props.project, props.routine.routineId, { enabled }))} />} />
  );
  return <ContextMenu trigger={row()}><RoutineItems project={props.project} routine={props.routine} /></ContextMenu>;
}

export function WatchPage(props: { project: ThreadView; watchId?: string }) {
  const book = workstreamBook(() => props.project);
  const open = signal(props.watchId ?? null);
  const own = () => book().watches.filter((watch) => watch.kind === "findings" || watch.kind === "daily");
  const outside = () => groupOrder.map((group) => ({ group, watches: book().watches.filter(outsideGroups[group].has) })).filter(({ watches }) => watches.length > 0);
  const learned = () => book().entries.filter((entry) => entry.by === "votes").length;
  const toggle = (watchId: string) => open.set(open() === watchId ? null : watchId);
  return (
    <Stage project={props.project} testID="project-watch" title={t("watch.title")} icon={<Icon name="bell" tone="2" />}>
    <PaneScroll project={props.project} class="px-2 pb-8" place={`project-watch:${threadKey(props.project)}`}>
      <Waiting loaded={book().watchesLoaded} error={book().error}>
        <Group label={t("watch.group.findings")}>
          <Each of={own()} key={(watch) => watch.watchId}>{(watch) => <WatchRow project={props.project} watch={watch()} open={false} />}</Each>
        </Group>
        <Group label={t("watch.group.outside")} note={t("watch.outsideRule")} end={
          <ControlRow height={24}><IconButton icon="plus" label={t("watch.new")} tip testID="watch-new" onPress={() => startTalk(props.project, "watch")} /></ControlRow>
        }>
          <If when={outside().length === 0}><View class="px-2 pb-1"><Txt size="small" tone="3" testID="watch-outside-empty">{t("watch.outsideEmpty")}</Txt></View></If>
          <Each of={outside()} key={(entry) => entry.group}>
            {(entry) => (
              <View class="pb-1">
                <View class="h-7 justify-end px-2"><Txt size="small" tone="4">{outsideGroups[entry().group].label()}</Txt></View>
                <Each of={entry().watches} key={(watch) => watch.watchId}>
                  {(watch) => <WatchRow project={props.project} watch={watch()} open={open() === watch().watchId} onToggle={() => toggle(watch().watchId)} />}
                </Each>
              </View>
            )}
          </Each>
        </Group>
        <Group label={t("workstream.routines")} end={
          <ControlRow height={24}><IconButton icon="plus" label={t("routine.new")} tip testID="routines-new" onPress={() => startTalk(props.project, "routine")} /></ControlRow>
        }>
          <If when={book().routines.length > 0} else={<View class="px-2 pb-1"><Txt size="small" tone="3" testID="routines-empty">{t("routine.emptyHint")}</Txt></View>}>
            <Each of={book().routines} key={(routine) => routine.routineId}>{(routine) => <RoutineRow project={props.project} routine={routine()} />}</Each>
          </If>
        </Group>
        <View class="mt-4 border-t border-line-1 pt-2">
          <Row testID="watch-learned" icon={<Icon name="thumb-up" tone="3" />} title={t("memory.learned")} text={learned() ? tn("watch.learnedCount", learned()) : t("watch.learnedNone")}
            end={<Icon name="chevron-right" size={14} tone="4" />} onPress={() => showProjectPage(props.project, { kind: "memory", shown: "learned" })} />
        </View>
      </Waiting>
    </PaneScroll>
    </Stage>
  );
}
