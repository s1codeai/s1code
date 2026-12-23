import { signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import type { ForgeReactionView, SetReactionView } from "../../store/types";
import { Avatar } from "../../ui/Avatar";
import { Markdown } from "../../ui/Markdown";
import { Menu, MenuIconTrigger, MenuItem } from "../../ui/Menu";
import { Spinner } from "../../ui/motion";
import { Txt } from "../../ui/Txt";
import { openWebLink } from "../thread/open";
import { ageOf } from "./PullRequestContent";
import { ReviewReactions } from "./ReviewFields";

export function TimelineRow(props: { mark: JSX.Element; last: boolean; children: JSX.Element }) {
  return <View class="min-w-0 flex-row gap-2.5 pl-2.5">
    <View class="relative w-5 shrink-0 items-center">
      <View class="absolute left-2.5 -translate-x-1/2 top-0 w-px bg-line-1" classList={{ "bottom-0": !props.last, "h-4": props.last }} />
      <View class="h-8 items-center justify-center"><View class="h-6 items-center justify-center bg-background">{props.mark}</View></View>
    </View>
    <View class="min-w-0 flex-1">{props.children}</View>
  </View>;
}

export function EventLine(props: { label: string; time: string; testID?: string; actions?: JSX.Element }) {
  return <View class="group min-h-8 min-w-0 flex-row items-center gap-2" testID={props.testID}>
    <Txt size="small" shrink lines={2} tone="2">{props.label}</Txt>
    <Txt size="small" tone="3" tabular>{ageOf(props.time, "ago")}</Txt>
    {props.actions}
  </View>;
}

export function CommentBody(props: {
  author?: string | null; avatarUrl?: string | null; avatar?: boolean; verdict?: string; body: string; createdAt: string; sending?: boolean;
  reactions: ForgeReactionView[]; writable: boolean; testID: string; react: (content: SetReactionView["content"], reacted: boolean) => Promise<boolean>;
}) {
  const author = () => props.author ?? t("pr.unknownAuthor");
  return <View class="group relative min-w-0 gap-0.5" classList={{ "opacity-60": props.sending === true }} testID={props.testID}>
    <View class="h-5 min-w-0 flex-row items-center gap-1.5">
      <If when={props.avatar}><Avatar size={16} name={author()} src={props.avatarUrl} /></If>
      <Txt size="small" weight="medium" lines={1} shrink>{author()}</Txt>
      <If when={props.verdict}>{(text) => <Txt size="small" tone="3" lines={1} shrink>{text()}</Txt>}</If>
      <If when={!props.sending} else={<Spinner size={14} label={t("forge.posting")} />}>
        <Txt size="small" tone="3" tabular>{ageOf(props.createdAt, "ago")}</Txt>
      </If>
    </View>
    <If when={props.body}><Markdown text={props.body} size="small" onLinkPress={openWebLink} /></If>
    <If when={!props.sending}>
      <ReviewReactions values={props.reactions} allowed={props.writable} save={props.react} />
    </If>
  </View>;
}

export function useActivityFilter<Filter extends string, Kind extends string>(labels: Record<Filter | "all", () => string>, kinds: Record<Filter | "all", readonly Kind[]>) {
  const choices = Object.keys(labels) as (Filter | "all")[];
  const filter = signal<Filter | "all">("all");
  return {
    shows: (kind: Kind) => kinds[filter()].includes(kind),
    menu: () => <Menu label={t("pr.filterActivity")} align="end"
      trigger={<MenuIconTrigger icon="filter" size="small" label={t("pr.filterActivity")} active={filter() !== "all"} testID="pr-activity-filter" />}>
      <Each of={choices} key={(value) => value}>
        {(value) => <MenuItem label={labels[value()]()} checkable checked={filter() === value()} onSelect={() => filter.set(value())} />}
      </Each>
    </Menu>,
  };
}
