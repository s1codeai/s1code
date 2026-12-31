import { Canvas, token, View, type CanvasRenderingContext2D } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import type { FailureCode, GitDiffFileView, GitFileStatus, GitHistoryCommitView, GitHistorySync, HistoryRowView } from "../../store/types";
import { DiffCounts } from "../../shared/DiffCounts";
import { openFileInWorkbench } from "../../shared/panes";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { ContextMenu } from "../../ui/Menu";
import { Spinner } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { SkeletonBar } from "../../ui/Skeleton";
import type { Tone } from "../../ui/styles";
import { tag } from "../../ui/styles";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { prState, pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { baseName } from "../thread/paths";
import { CommitMenu } from "./CommitMenu";
import { ChangedFileItems } from "./FileItems";
import { gitLetter } from "./fileTree";
import { workspaceFile } from "./FileView";
import { chipKey, commitAge, type HistoryChip } from "./history";

const colors = ["chart-1", "chart-4", "chart-2", "chart-3"] as const;
const laneColor = (index: number) => token(colors[index % colors.length] ?? colors[0]);
const stroke = 1.5;
const dash = [2, 3];
const middle = 14;

export const laneX = (column: number, step: number) => 16 + column * step;
export const graphWidth = (columns: number, step: number) => laneX(Math.max(1, columns) - 1, step) + 10;
export const laneStep = (columns: number) => 12 * Math.min(1, 8 / Math.max(1, columns));

export type Lanes = { step: number; columns: number };

function edgePath(cx: CanvasRenderingContext2D, from: number, to: number, start: number, end: number) {
  const bend = (end - start) * 0.65;
  cx.beginPath();
  cx.moveTo(from, start);
  if (from === to) cx.lineTo(to, end);
  else cx.bezierCurveTo(from, start + bend, to, end - bend, to, end);
  cx.stroke();
}

function drawEdges(cx: CanvasRenderingContext2D, row: HistoryRowView, lanes: Lanes, height: number, dirty: number | null) {
  const x = (column: number) => laneX(column, lanes.step);
  cx.lineWidth = stroke;
  for (const edge of row.edges) {
    const start = edge.kind === "outgoing" ? middle : 0;
    const end = edge.kind === "incoming" ? middle : height;
    const dashed = dirty !== null && edge.color === dirty && edge.kind !== "outgoing";
    cx.strokeStyle = dashed ? token("fg-4") : laneColor(edge.color);
    cx.setLineDash(dashed ? dash : []);
    edgePath(cx, x(edge.from), x(edge.to), start, end);
  }
  cx.setLineDash([]);
}

function dot(cx: CanvasRenderingContext2D, x: number, radius: number, fill: string, line?: string) {
  cx.beginPath();
  cx.arc(x, middle, radius, 0, 2 * Math.PI);
  cx.fillStyle = fill;
  cx.fill();
  if (line) {
    cx.strokeStyle = line;
    cx.lineWidth = stroke;
    cx.stroke();
  }
}

export function CommitGraph(props: { row: HistoryRowView; lanes: Lanes; head: boolean; dirty: number | null }) {
  return (
    <Canvas class="h-7 shrink-0" style={{ width: graphWidth(props.lanes.columns, props.lanes.step) }} draw={(cx, size) => {
      drawEdges(cx, props.row, props.lanes, size.height, props.dirty);
      const x = laneX(props.row.column, props.lanes.step);
      const color = laneColor(props.row.color);
      const merge = props.row.edges.filter((edge) => edge.kind === "outgoing").length > 1;
      if (props.head) {
        dot(cx, x, 4.75, token("background"), color);
        dot(cx, x, 2, color);
      } else if (merge) dot(cx, x, 3, token("background"), color);
      else dot(cx, x, 3.5, color);
    }} />
  );
}

export function DirtyGraph(props: { row: HistoryRowView; lanes: Lanes }) {
  return (
    <Canvas class="h-7 shrink-0" style={{ width: graphWidth(props.lanes.columns, props.lanes.step) }} draw={(cx, size) => {
      drawEdges(cx, props.row, props.lanes, size.height, props.row.color);
      cx.setLineDash(dash);
      for (const edge of props.row.edges.filter((edge) => edge.kind === "outgoing")) {
        cx.strokeStyle = token("fg-4");
        edgePath(cx, laneX(edge.from, props.lanes.step), laneX(edge.to, props.lanes.step), middle, size.height);
      }
      cx.setLineDash([]);
      dot(cx, laneX(props.row.column, props.lanes.step), 3.5, token("background"), token("fg-4"));
    }} />
  );
}

export function LaneRail(props: { row: HistoryRowView; lanes: Lanes }) {
  return (
    <Canvas class="shrink-0 self-stretch" style={{ width: graphWidth(props.lanes.columns, props.lanes.step) }} draw={(cx, size) => {
      cx.lineWidth = stroke;
      for (const [column, color] of props.row.bottom.entries()) {
        const x = laneX(column, props.lanes.step);
        cx.strokeStyle = laneColor(color);
        cx.beginPath();
        cx.moveTo(x, 0);
        cx.lineTo(x, size.height);
        cx.stroke();
      }
    }} />
  );
}

type ChipLook = { icon: IconName; tone: Tone; text: string; tip: string; trailing?: IconName; iconOnly?: boolean };

function chipLook(chip: HistoryChip, full: boolean): ChipLook {
  switch (chip.kind) {
    case "branch":
      return { icon: "branch", tone: "3", text: full ? chip.name : chip.label, trailing: chip.remote ? "cloud" : undefined,
        tip: chip.remote ? t("history.branchAndRemote", { name: chip.name, remote: `${chip.remote}/${chip.name}` }) : chip.name };
    case "remote":
      return { icon: "cloud", tone: "3", text: full ? chip.name : chip.label, tip: chip.name };
    case "tag":
      return { icon: "tag", tone: "3", text: chip.name, tip: t("history.tag", { name: chip.name }) };
    case "pr": {
      const info = { state: chip.pr.state, isDraft: chip.pr.draft };
      const state = prState(info);
      return { icon: pullRequestIcon(info), tone: pullRequestTone(info),
        text: full ? t("history.prState", { number: chip.pr.number, state }) : t("history.prNumber", { number: chip.pr.number }),
        tip: t("history.prTip", { number: chip.pr.number, state }) };
    }
    case "thread":
      return { icon: chip.thread.worktree ? "worktree" : "chat", tone: "3", text: chip.thread.title, iconOnly: !full,
        tip: t("history.chatTip", { title: chip.thread.title }) };
  }
}

export function Chip(props: { chip: HistoryChip; full?: boolean; narrow?: boolean }) {
  const look = () => chipLook(props.chip, props.full === true);
  const middleCut = () => props.chip.kind === "branch" || props.chip.kind === "remote";
  return (
    <View testID={`history-chip-${chipKey(props.chip)}`} tooltip={<Tip label={look().tip} />}
      class={`min-w-0 gap-1 ${tag}`}
      classList={{ "px-1.5": !look().iconOnly, "px-1": look().iconOnly === true, "shrink-0": !middleCut() || props.full === true }}
      style={props.full || !middleCut() ? undefined : { maxWidth: props.narrow ? 120 : 168 }}>
      <Icon name={look().icon} size={14} tone={look().tone} />
      <If when={!look().iconOnly}>
        <Txt size="small" tone="2" lines={1} middle={middleCut()} shrink>{look().text}</Txt>
      </If>
      <If when={look().trailing}>{(icon) => <Icon name={icon()} size={14} tone="3" />}</If>
    </View>
  );
}

export function RowChips(props: { chips: HistoryChip[]; keep: number; narrow: boolean }) {
  const shown = () => props.chips.slice(0, props.keep);
  const rest = () => props.chips.length - shown().length;
  return (
    <View class="min-w-0 shrink-0 flex-row items-center gap-1 pl-1" style={{ maxWidth: "56%" }}>
      <Each of={shown()} key={chipKey}>
        {(chip) => <Chip chip={chip()} narrow={props.narrow} />}
      </Each>
      <If when={rest() > 0}>
        <View class={`shrink-0 px-1.5 ${tag}`}
          tooltip={<Tip label={t("history.moreChips", { count: rest() })} />}>
          <Txt size="small" tone="2" tabular>{t("history.moreBadges", { count: rest() })}</Txt>
        </View>
      </If>
    </View>
  );
}

export function TimeCell(props: { text: string }) {
  return (
    <View class="w-11 shrink-0 items-end">
      <Txt size="small" tone="4" lines={1} tabular>{props.text}</Txt>
    </View>
  );
}

export function CommitRow(props: {
  item: GitHistoryCommitView; lanes: Lanes; head: boolean; dirty: number | null;
  chips: HistoryChip[]; keep: number; narrow: boolean; now: number; expanded: boolean; onPress: () => void; onOpen: () => void;
}) {
  const subject = () => props.item.commit.subject || t("history.noMessage");
  const line = () => (
    <Pressable shape="row" label={t("history.commitDetails", { subject: subject() })} expanded={props.expanded} selected={props.expanded}
      tooltip={<Tip label={subject()} />} testID={`history-commit-${props.item.commit.short}`} onPress={props.onPress}>
      <View class="h-7 min-w-0 flex-row items-center gap-1 pr-1.5">
        <CommitGraph row={props.item.row} lanes={props.lanes} head={props.head} dirty={props.dirty} />
        <Txt lines={1} grow shrink weight={props.head ? "semibold" : "normal"}>{subject()}</Txt>
        <If when={props.chips.length > 0}>
          <RowChips chips={props.chips} keep={props.keep} narrow={props.narrow} />
        </If>
        <TimeCell text={commitAge(props.item.commit.timeMs, props.now)} />
      </View>
    </Pressable>
  );
  return <CommitMenu sha={props.item.commit.sha} title={subject()} open={props.onOpen} trigger={line()} />;
}

export function DirtyRow(props: { row: HistoryRowView; lanes: Lanes; files: number; onPress: () => void }) {
  return (
    <Pressable shape="row" label={t("history.openUncommitted", { count: props.files })} tooltip={<Tip label={t("history.openUncommittedTip")} />}
      testID="history-uncommitted" onPress={props.onPress}>
      <View class="h-7 min-w-0 flex-row items-center gap-1 pr-1.5">
        <DirtyGraph row={props.row} lanes={props.lanes} />
        <Txt lines={1} tone="2" shrink>{t("history.uncommittedChanges")}</Txt>
        <View class="min-w-0 flex-1 pl-2">
          <Txt size="small" tone="4" lines={1} tabular>{tn("history.fileCount", props.files)}</Txt>
        </View>
      </View>
    </Pressable>
  );
}

function MoreGlyph(props: { busy: boolean; width: number }) {
  return (
    <View class="relative h-7 shrink-0" style={{ width: props.width }}>
      <If when={!props.busy}>
        <Canvas class="absolute inset-0" draw={(cx) => {
          cx.lineWidth = stroke;
          cx.strokeStyle = token("fg-4");
          cx.setLineDash(dash);
          cx.beginPath();
          cx.moveTo(laneX(0, 12), 0);
          cx.lineTo(laneX(0, 12), 7);
          cx.stroke();
          cx.setLineDash([]);
        }} />
      </If>
      <View class="absolute top-0 h-7 w-3.5 items-center justify-center" style={{ left: laneX(0, 12) - 7 }}>
        <If when={props.busy} else={<Icon name="arrow-down" size={14} tone="3" />}>
          <Spinner size={14} tone="3" />
        </If>
      </View>
    </View>
  );
}

export function LoadMoreRow(props: { lanes: Lanes; busy: boolean; failure: FailureCode | null; onPress: () => void }) {
  const text = () => {
    if (props.busy) return t("history.loadingMore");
    return props.failure ? t("history.loadMoreFailed") : t("history.loadMore");
  };
  return (
    <Pressable shape="row" label={t("history.loadMore")} disabled={props.busy} keepDisabledOpacity testID="history-load-more" onPress={props.onPress}>
      <View class="h-7 min-w-0 flex-row items-center gap-1 pr-1.5">
        <MoreGlyph busy={props.busy} width={graphWidth(props.lanes.columns, props.lanes.step)} />
        <Txt lines={1} shrink tone={props.failure && !props.busy ? "warning" : "3"} hoverTone={props.failure ? undefined : "1"}>{text()}</Txt>
      </View>
    </Pressable>
  );
}

const widths = ["w-52", "w-38", "w-60", "w-45", "w-30", "w-65"] as const;

export function GraphSkeleton() {
  const lanes = { step: 12, columns: 1 };
  return (
    <View testID="history-skeleton" class="px-2" accessibilityElementsHidden>
      <Each of={Array.from({ length: 12 }, (_, index) => index)}>
        {(index) => (
          <View class="h-7 flex-row items-center gap-1 pr-1.5">
            <Canvas class="h-7 shrink-0" style={{ width: graphWidth(lanes.columns, lanes.step) }} draw={(cx, size) => {
              const x = laneX(0, 12);
              cx.lineWidth = stroke;
              cx.strokeStyle = token("surface-4");
              cx.beginPath();
              cx.moveTo(x, 0);
              cx.lineTo(x, size.height);
              cx.stroke();
              dot(cx, x, 3.5, token("background"), token("surface-4"));
            }} />
            <SkeletonBar class={`h-2.5 min-w-0 shrink ${widths[index() % widths.length] ?? widths[0]}`} fill="soft" />
            <View class="flex-1" />
            <SkeletonBar class="h-2.5 w-5.5" fill="soft" />
          </View>
        )}
      </Each>
    </View>
  );
}

const statusTones: Record<GitFileStatus, Tone> = {
  added: "success", untracked: "success", deleted: "destructive", renamed: "warning", modified: "warning", conflicted: "destructive",
};

export function FileRow(props: { file: GitDiffFileView; onPress: () => void }) {
  const letter = () => gitLetter(props.file.status);
  const name = () => baseName(props.file.path);
  const line = () => (
    <Pressable shape="row" label={props.file.path} tooltip={<Tip label={t("history.openFileTip")} />}
      testID={`history-file-${props.file.path}`} onPress={props.onPress}>
      <View class="h-7 min-w-0 flex-row items-center gap-1.5 pr-1.5 pl-3">
        <View class="w-3 shrink-0 items-center">
          <Txt size="small" weight="medium" tone={statusTones[props.file.status]} tabular>{letter()}</Txt>
        </View>
        <Txt lines={1} shrink>{name()}</Txt>
        <View class="min-w-0 flex-1">
          <Txt size="small" tone="4" lines={1}>{props.file.path.slice(0, -name().length).replace(/\/$/, "")}</Txt>
        </View>
        <DiffCounts added={props.file.additions} removed={props.file.deletions} compact />
      </View>
    </Pressable>
  );
  return (
    <ContextMenu trigger={line()}>
      <ChangedFileItems path={props.file.path} deleted={props.file.status === "deleted"} subject={workspaceFile(props.file.path)}
        open={() => openFileInWorkbench(props.file.path)} />
    </ContextMenu>
  );
}

export const syncIcons: Record<GitHistorySync, IconName> = { incoming: "arrow-down", outgoing: "arrow-up" };
export const syncWords: Record<GitHistorySync, () => string> = { incoming: () => t("history.notPulled"), outgoing: () => t("history.notPushed") };
