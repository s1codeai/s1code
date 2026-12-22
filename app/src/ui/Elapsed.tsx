import { signal } from "nsh";
import { formatElapsed } from "../i18n/format";
import { pending } from "../lib/timers";
import { Txt } from "./Txt";

const TICK_MS = 1_000;

export function Elapsed(props: { since: number; testID?: string }) {
  const now = signal(Date.now());
  const ticker = pending();
  ticker.every(TICK_MS, () => now.set(Date.now()));
  return <Txt size="small" tone="3" tabular testID={props.testID}>{formatElapsed(now() - props.since)}</Txt>;
}
