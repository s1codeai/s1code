import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { joinParts } from "../../i18n/format";
import type { IssueCommentsLoad, IssueCommentView, IssueDetailView, IssueEventKind, IssueEventView, IssueFailure } from "../../store/types";
import { Avatar } from "../../ui/Avatar";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { errorStatus, StatusLine } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { VirtualRows } from "../../ui/VirtualRows";
import { issueError } from "../thread/Issues";
import { openWebLink } from "../thread/open";
import type { IssueWrites } from "./IssueWrites";
import { ReadSkeleton } from "./ReadStates";
import { isSending } from "./optimistic";
import { CommentBody, EventLine, TimelineRow, useActivityFilter } from "./Timeline";

type Phrase = (values: { actor: string; detail: string }) => string;
const eventText: Record<IssueEventKind, { text: Phrase; joins: boolean }> = {
  closed: { text: (values) => t("issue.eventClosed", values), joins: false },
  reopened: { text: (values) => t("issue.eventReopened", values), joins: false },
  labeled: { text: (values) => t("issue.eventLabeled", values), joins: true },
  unlabeled: { text: (values) => t("issue.eventUnlabeled", values), joins: true },
  assigned: { text: (values) => values.actor === values.detail ? t("issue.eventSelfAssigned", values) : t("issue.eventAssigned", values), joins: true },
  unassigned: { text: (values) => t("issue.eventUnassigned", values), joins: true },
  renamed: { text: (values) => t("issue.eventRenamed", values), joins: false },
  referenced: { text: (values) => t("issue.eventReferenced", values), joins: false },
};

type Row =
  | { kind: "comment"; id: string; time: string; item: IssueCommentView }
  | { kind: "event"; id: string; time: string; items: IssueEventView[] };

type Filter = "all" | "comments" | "events";
const filterLabels: Record<Filter, () => string> = {
  all: () => t("pr.activityAll"), comments: () => t("pr.activityComments"), events: () => t("issue.activityEvents"),
};
const filterKinds: Record<Filter, readonly Row["kind"][]> = { all: ["comment", "event"], comments: ["comment"], events: ["event"] };
export const useIssueActivityFilter = () => useActivityFilter<Filter, Row["kind"]>(filterLabels, filterKinds);

export function issueRows(comments: IssueCommentView[], events: IssueEventView[]): Row[] {
  const rows = [
    ...comments.map((item): Row => ({ kind: "comment", id: `comment-${item.id}`, time: item.createdAt, item })),
    ...events.map((item): Row => ({ kind: "event", id: `event-${item.id}`, time: item.createdAt, items: [item] })),
  ].sort((a, b) => Date.parse(b.time) - Date.parse(a.time));
  const merged: Row[] = [];
  for (const row of rows) {
    const last = merged.at(-1);
    const [before, item] = [last?.kind === "event" ? last.items[0] : undefined, row.kind === "event" ? row.items[0] : undefined];
    if (last?.kind === "event" && item && before?.kind === item.kind && before.actor === item.actor && eventText[item.kind].joins) last.items.unshift(item);
    else merged.push(row);
  }
  return merged;
}

export function earlier(read: IssueCommentView[], next: IssueCommentView[]): IssueCommentView[] {
  const start = Math.min(...next.map(({ createdAt }) => Date.parse(createdAt)));
  const again = new Set(next.map(({ id }) => id));
  return read.filter((comment) => !again.has(comment.id) && Date.parse(comment.createdAt) <= start);
}

export function eventLine(items: IssueEventView[]) {
  const [first] = items;
  return first ? eventText[first.kind].text({ actor: first.actor ?? t("pr.unknownAuthor"), detail: joinParts(items.flatMap(({ detail }) => detail ?? [])) }) : "";
}

export function IssueActivity(props: {
  detail: IssueDetailView; writes: IssueWrites; refreshing: boolean; shows: ReturnType<typeof useIssueActivityFilter>["shows"];
  loadOlder: (cursor: string) => Promise<IssueCommentsLoad>;
}) {
  const { writes } = props;
  const older = signal<IssueCommentsLoad | null>(null);
  const error = signal<IssueFailure | null>(null);
  const read = () => [...(older()?.comments ?? []), ...props.detail.comments];
  const cursor = () => older() ? older()?.nextCursor : props.detail.commentsCursor;
  const seed = computed(() => props.detail.comments);
  let shown = seed();
  watch(seed, (next) => {
    const before = shown;
    shown = next;
    if (before === next) return;
    error.set(null);
    older.update((page) => page && props.detail.commentsCursor ? { ...page, comments: earlier([...page.comments, ...before], next) } : null);
  });
  const load = task(async () => {
    const before = cursor();
    if (!before || props.refreshing) return;
    const asked = seed();
    const page = await props.loadOlder(before).catch(() => null);
    if (seed() !== asked || props.refreshing) return;
    if (!page || page.error) {
      error.set(page?.error ?? "failed");
      return;
    }
    const seen = new Set(read().map((comment) => comment.id));
    error.set(null);
    older.set({ ...page, comments: [...page.comments.filter((comment) => !seen.has(comment.id)), ...(older()?.comments ?? [])] });
  });
  const rows = computed(() => issueRows(props.shows("comment") ? writes.comments(read()) : [], props.shows("event") ? writes.timeline()?.events ?? [] : []));
  const last = () => rows().at(-1)?.id;
  const cut = () => props.detail.commentsTruncated && !props.detail.commentsCursor;
  return <View testID="issue-activity-rows">
    <If when={!rows().length && !cut()}>
      <If when={writes.timelineLoading() && !writes.timeline()} else={<View class="h-8 justify-center"><Txt size="small" tone="3">{t("issue.noActivity")}</Txt></View>}>
        <ReadSkeleton timeline testID="issue-activity-loading" />
      </If>
    </If>
    <VirtualRows each={rows()} keyExtractor={(row) => row.id} estimatedItemSize={40}>
      {(row) => {
        const comment = () => { const value = row(); return value.kind === "comment" ? value.item : undefined; };
        const events = () => { const value = row(); return value.kind === "event" ? value.items : undefined; };
        const actor = () => comment()?.author ?? events()?.[0]?.actor;
        const link = () => events()?.[0]?.url;
        return <TimelineRow last={row().id === last()} mark={<Avatar size={comment() ? 20 : 16} name={actor() ?? ""} src={writes.avatarOf(actor())} />}>
          <If when={comment()} else={
            <EventLine label={eventLine(events() ?? [])} time={row().time} testID="issue-event" actions={<If when={link()}>
              {(url) => <View class="opacity-0 group-hover:opacity-100 focus-within:opacity-100">
                <IconButton size="small" icon="arrow-right" label={t("issue.openReference")} tip onPress={() => openWebLink(url())} />
              </View>}
            </If>} />
          }>
            {(item) => <View class="py-1.5"><CommentBody testID="issue-comment" author={item().author} body={item().body} createdAt={item().createdAt}
              sending={isSending(item().id)} reactions={item().reactions} writable={writes.can("canComment")}
              react={(content, reacted) => writes.react({ subjectId: item().id, content, reacted })} /></View>}
          </If>
        </TimelineRow>;
      }}
    </VirtualRows>
    <If when={cursor() && props.shows("comment")}>
      <View class="flex-row pl-8 pt-1">
        <Button size="small" label={t("issue.loadOlder")} busy={load.busy()} disabled={props.refreshing || load.busy()} testID="issue-load-older" onPress={() => void load()} />
      </View>
    </If>
    <If when={error()}>{(reason) => <View class="pl-10"><StatusLine status={errorStatus(issueError(reason()))} multiline /></View>}</If>
    <If when={cut()}><View class="pl-10 pt-1"><Txt tone="3" size="small">{t("issue.commentsTruncated")}</Txt></View></If>
  </View>;
}
