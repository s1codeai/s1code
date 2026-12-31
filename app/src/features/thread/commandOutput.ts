import { computed, type Accessor } from "nsh";
import { t } from "nsh/i18n";
import { sustained } from "../../lib/reactive";
import { snapshotResource } from "../../lib/snapshot";
import { isOnline } from "../../store/session";
import { commandOutput, recentOutput } from "../../store/threads";
import type { CommandOutputView, ItemView } from "../../store/types";
import { ROUTINE_DELAY_MS } from "./DeliveryLine";
import { ThreadScopeContext } from "./scope";

type Whole = { place: string; output: CommandOutputView };

export const isRunning = ({ status }: ItemView) => status === "pending" || status === "running";
export const isSilent = ({ head, tail, omitted }: CommandOutputView) => !head && !tail && !omitted;

export type VisibleOutput = CommandOutputView & { partial?: string; waiting?: boolean };

export function shownOutput(value: () => ItemView): Accessor<VisibleOutput> {
  const scope = ThreadScopeContext();
  const envId = () => scope.envId() ?? "";
  const threadId = () => scope.threadId() ?? "";
  const online = () => isOnline(envId());
  const place = () => JSON.stringify([envId(), threadId(), value().itemId]);
  const read = snapshotResource(
    () => (value().outputDeferred && online() ? JSON.stringify([place(), value().updatedAt, value().status]) : null),
    recentOutput,
    (key) => commandOutput(envId(), threadId(), value().itemId, isRunning(value()) ? undefined : key),
    { scope: place, inTurn: true },
  );
  const whole = computed<Whole | null>((previous: Whole | null | undefined) => {
    const { outputDeferred, outputHead: head, outputTail: tail, omittedBytes: omitted } = value();
    const output = outputDeferred ? read() : { head, tail, omitted };
    if (output && !output.error) return { place: place(), output };
    if (output && !isRunning(value()) && !read.loading()) return null;
    return previous?.place === place() && !isSilent(previous.output) ? previous : null;
  });
  const coming = computed(() => whole() === null && online() && !read()?.error);
  const overdue = sustained(coming, ROUTINE_DELAY_MS);
  const preview = computed<string | null>((shown: string | null | undefined) => (shown === place() || overdue() || !coming() ? place() : null));
  return () => {
    const found = whole();
    if (found) return found.output;
    if (preview() === null) return { head: "", tail: "", omitted: 0, waiting: true };
    const error = read()?.error;
    const waiting = online() ? t("result.partial") : t("result.offline");
    const partial = error ? undefined : waiting;
    return { head: "", tail: value().outputTail, omitted: 0, error, partial };
  };
}
