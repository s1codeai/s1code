import { computed, type Accessor } from "nsh";
import { t } from "nsh/i18n";
import { clause, joinDots, joinParts } from "../../i18n/format";
import { moment, watch } from "../../lib/reactive";
import { connectionDetail } from "../../shared/connection";
import { environmentName } from "../../shared/names";
import { recovering } from "../../store/recovery";
import { environmentOf, isOnline } from "../../store/session";
import { updateMachine } from "../../store/updates";
import { isNarrow } from "../../ui/layout";
import { canRetry, retry } from "../environments/actions";
import { updateAction } from "../updates/actions";
import { progressText, updateFailure } from "../updates/presentation";
import { visibleUpdateRun } from "../updates/progress";
import { followPlace, placeOutcome, reportedStep, updating, type PlaceSeen } from "./placeStep";

export type PlaceStatus = {
  state: "updating" | "offline" | "failed" | "done";
  text: string;
  iconOnly?: boolean;
  update?: boolean;
  restarting?: boolean;
  percent?: number;
  tip?: string;
  updateCard?: boolean;
  onPress?: () => void;
};

const FINISH_MS = 2_000;

export function placeStatus(envId: () => string | undefined, identity: () => unknown): Accessor<PlaceStatus | undefined> {
  const machine = () => {
    const id = envId();
    return id ? updateMachine(id) : undefined;
  };
  const link = (): PlaceSeen["link"] => {
    const id = envId();
    if (id === undefined || isOnline(id)) return "online";
    const connection = environmentOf(id)?.connection;
    return connection !== undefined && recovering[connection] ? "recovering" : "down";
  };
  const seen = computed<PlaceSeen>((before: PlaceSeen | undefined) =>
    followPlace(before, { identity: identity(), step: reportedStep(machine()?.progress, visibleUpdateRun()?.phase), link: link() }));
  const step = () => seen().step;
  const done = moment<PlaceStatus>(FINISH_MS);
  let last = seen();
  watch(seen, (next) => {
    const outcome = placeOutcome(last, next);
    last = next;
    if (outcome === "clear") done.clear();
    else if (outcome === "updated") done.show({ state: "done", text: progressText("done"), iconOnly: true, update: true });
    else if (outcome === "back") done.show({ state: "done", text: t("env.back"), iconOnly: true });
  });
  const reason = () => {
    const failure = machine()?.failure;
    return failure ? updateFailure(failure) : undefined;
  };
  const offline = (id: string): PlaceStatus => {
    const env = environmentOf(id);
    const detail = joinDots([environmentName(env, id), clause(connectionDetail(env))]);
    const failure = step() === "failed" ? reason() : undefined;
    return {
      state: "offline",
      text: t("place.offline"),
      iconOnly: true,
      tip: failure ? joinDots([detail, t("updates.lastFailed", { reason: clause(failure) })]) : detail,
      onPress: env && canRetry(env) ? () => retry(env) : undefined,
    };
  };
  return () => {
    const id = envId();
    if (!id) return undefined;
    const current = machine();
    const updateCard = visibleUpdateRun()?.machines.some((row) => row.envId === id);
    if (updating(step())) {
      const restarting = step() === "restarting";
      const measured = current?.progress === "ready" ? 100 : current?.percent ?? undefined;
      const percent = restarting ? undefined : measured;
      const text = restarting ? t("place.restarting")
        : joinParts([t("place.updating"), ...(percent === undefined ? [] : [t("updates.percent", { percent: Math.round(percent) })])]);
      return { state: "updating", iconOnly: true, update: true, restarting, text, percent, tip: updateCard ? undefined : text, updateCard };
    }
    if (seen().link === "down") return offline(id);
    const finished = done.value();
    if (finished) return finished;
    if (step() !== "failed" || !updateCard) return undefined;
    const retryRun = visibleUpdateRun()?.failed && !isNarrow() ? updateAction().press : undefined;
    return { state: "failed", text: progressText("failed"), update: true, updateCard, onPress: retryRun };
  };
}
