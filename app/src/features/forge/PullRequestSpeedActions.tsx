import { computed, keymap, signal, View, type KeyEvent, type MouseEvent, type Point } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { windowFocused } from "../../lib/windowFocus";
import { loadForgeStack, loadForgePullRequest, pullRequestRunAction } from "../../store/forge";
import type { ForgeEntryView, ForgeListOptions, RunActionView } from "../../store/types";
import { Tip } from "../../ui/Tip";
import { Button } from "../../ui/Button";
import { pressedSlot } from "../../ui/failure";
import { report } from "../../shared/feedback";
import { dropRowOverride, forgeRowIdentity, overlayRow, rowOverrides, setRowOverride } from "./listState";
import { reviewMergeMethod } from "./PullRequestActions";
import { forgeWritable, reviewWrite } from "./writes";
import { logShownFailure } from "../../lib/problems";

type Action = Extract<RunActionView["action"], "close" | "merge" | "ready" | "reopen">;
type Sweep = { origin: string; group: string; point: Point; keys: Set<string>; active: boolean };
const labels: Record<Action, () => string> = {
  close: () => t("review.close"),
  merge: () => t("pr.merge"),
  ready: () => t("pr.readyForReview"),
  reopen: () => t("review.reopen"),
};

export function speedActions(row: ForgeEntryView): Action[] {
  if (row.pullRequestState === "closed") return ["reopen"];
  if (row.pullRequestState !== "open") return [];
  return row.draft ? ["close", "ready"] : ["close", "merge"];
}

const working = signal(new Set<string>());
const keyOf = (row: ForgeEntryView) => forgeRowIdentity(row.url);
const canClose = (row: ForgeEntryView) => row.pullRequestState === "open" && forgeWritable(row.target.envId)
  && !working().has(keyOf(row));

function mergeBlocker(row: ForgeEntryView) {
  if (row.mergeability === "conflicting") return t("review.conflictingMerge");
  if (row.stackNumber || row.stackMember) return t("review.stackMergeTip");
  return undefined;
}

async function perform(row: ForgeEntryView, action: Action) {
  const key = keyOf(row);
  if (working().has(key) || !forgeWritable(row.target.envId) || (action === "merge" && mergeBlocker(row))) return false;
  const slot = pressedSlot();
  working.update((current) => new Set(current).add(key));
  try {
    const panel = !row.headSha || action === "merge" ? (await loadForgePullRequest(row.target, "description")).panel : null;
    const sha = row.headSha ?? panel?.headSha;
    const mergeMethod = action === "merge" ? reviewMergeMethod(row.target, panel?.mergeMethods ?? []) : undefined;
    if (!sha || (action === "merge" && !mergeMethod)) throw new Error("Pull request action unavailable");
    if (action === "merge") {
      if (!panel?.canMerge || panel.headSha !== sha) {
        report({ ok: false }, () => t("pr.targetChanged"), slot);
        return false;
      }
      const membership = await loadForgeStack(row.target, panel.baseBranch, panel.headBranch);
      if (membership.error || membership.stack) {
        report({ ok: false }, () => membership.stack ? t("review.stackMergeTip") : t("review.retryStack"), slot);
        return false;
      }
    } else setRowOverride(row.url, action);
    const ok = await reviewWrite(() => pullRequestRunAction(row.target, sha, { action, mergeMethod: mergeMethod ?? undefined, expectedVersion: action === "merge" ? panel?.version ?? undefined : undefined }), undefined, slot);
    if (!ok) dropRowOverride(key);
    return ok;
  } catch (error) {
    logShownFailure("Pull request action failed", row.url, error);
    report({ ok: false }, () => t("pr.loadFailed"), slot);
    return false;
  } finally {
    working.update((current) => new Set([...current].filter((id) => id !== key)));
  }
}

export function usePullRequestSpeedActions(
  groups: () => { key: string; rows: ForgeEntryView[] }[], options: () => ForgeListOptions, refresh: () => void,
) {
  const shift = signal(false);
  const sweep = signal<Sweep | null>(null);
  const expiry = pending();
  const now = signal(Date.now());
  const cancel = () => sweep.set(null);
  watch(windowFocused, (focused) => {
    if (!focused) { shift.set(false); cancel(); }
  });
  watch(options, cancel);
  watch(rowOverrides, (current) => {
    now.set(Date.now());
    const next = Math.min(...Array.from(current.values(), ({ until }) => until).filter((at) => at > now()));
    if (Number.isFinite(next)) expiry.after(Math.max(0, next - Date.now()), () => {
      now.set(Date.now());
      rowOverrides.update((saved) => new Map([...saved].filter(([, patch]) => patch.until > Date.now())));
    });
    return expiry.cancel;
  });
  watch(() => Boolean(sweep()), (active) => active ? keymap.bind("escape", cancel, { when: "always", overFocused: true }) : undefined);
  const onModifiers = ({ modifiers }: KeyEvent | MouseEvent) =>
    shift.set(modifiers.shift && !modifiers.alt && !modifiers.control && !modifiers.platform);
  const visible = (rows: ForgeEntryView[]) => !rowOverrides().size ? rows : rows.flatMap((row) => {
    const displayed = overlayRow(row, now());
    if (displayed === row) return [row];
    const filter = options();
    if (filter.state !== "all" && filter.state !== displayed.pullRequestState) return [];
    if (typeof filter.draft === "boolean" && filter.draft !== displayed.draft) return [];
    return [displayed];
  });
  const reconcile = (rows: ForgeEntryView[]) => {
    if (!rowOverrides().size) return;
    for (const row of rows) {
      const key = keyOf(row);
      const patch = rowOverrides().get(key);
      if (patch && !working().has(key) && (!patch.pullRequestState || row.pullRequestState === patch.pullRequestState)
        && (patch.draft === undefined || row.draft === patch.draft)) dropRowOverride(key);
    }
  };
  const range = computed(() => {
    const rows = groups().flatMap((group) => group.rows.map((row) => ({ group: group.key, row })));
    return { rows, positions: new Map(rows.map(({ row }, index) => [keyOf(row), index])) };
  });
  const move = (row: ForgeEntryView, event: MouseEvent) => {
    onModifiers(event);
    const current = sweep();
    if (!current) return;
    if (event.pressedButton !== "left") { cancel(); return; }
    if (!current.active && Math.hypot(event.pagePosition.x - current.point.x, event.pagePosition.y - current.point.y) < 6) return;
    const { rows, positions } = range();
    const from = positions.get(current.origin);
    const to = positions.get(keyOf(row));
    if (from === undefined || to === undefined) return cancel();
    const keys = rows.slice(Math.min(from, to), Math.max(from, to) + 1)
      .filter(({ group, row }) => group === current.group && canClose(row)).map(({ row }) => keyOf(row));
    sweep.set({ ...current, active: true, keys: new Set(keys) });
  };
  const leave = () => {
    const current = sweep();
    if (current) sweep.set({ ...current, keys: new Set(), active: true });
  };
  const single = async (row: ForgeEntryView, action: Action) => {
    if (sweep()?.active) return;
    cancel();
    if (await perform(row, action)) refresh();
  };
  const finish = async (event: MouseEvent) => {
    if (event.button !== "left") return;
    const current = sweep();
    if (!current?.active) return;
    const rows = groups().find((group) => group.key === current.group)?.rows ?? [];
    const batch = rows.filter((row) => current.keys.has(keyOf(row)) && canClose(row));
    await Promise.all(batch.map((row) => perform(row, "close")));
    cancel();
    if (batch.length) refresh();
  };
  return { shift, sweep, visible, move, finish, single, leave, reconcile, onModifiers };
}

type Speed = ReturnType<typeof usePullRequestSpeedActions>;
export function PullRequestSpeedActions(props: { row: ForgeEntryView; speed: Speed; group: string }) {
  const key = () => keyOf(props.row);
  const busy = computed(() => working().has(key()));
  return <If when={props.speed.shift() || busy() || props.speed.sweep()?.keys.size}>
    <Each of={speedActions(props.row)} key={(action) => action}>
      {(action) => <View tooltip={action() === "merge" && mergeBlocker(props.row) ? <Tip label={mergeBlocker(props.row) ?? ""} /> : undefined} onTouchStart={(event) => {
        if (action() !== "close" || !canClose(props.row)) return;
        const touch = event.changedTouches[0];
        if (touch && touch.pointerType !== "touch") props.speed.sweep.set({
          origin: key(), group: props.group, point: { x: touch.pageX, y: touch.pageY }, keys: new Set([key()]), active: false,
        });
      }}>
        <Button variant="outline" size="small" label={labels[action()]()} testID={`forge-speed-${action()}`}
          selected={action() === "close" && props.speed.sweep()?.keys.has(key())}
          busy={busy()} disabled={busy() || !forgeWritable(props.row.target.envId) || (action() === "merge" && Boolean(mergeBlocker(props.row)))}
          onPress={() => void props.speed.single(props.row, action())} />
      </View>}
    </Each>
  </If>;
}
