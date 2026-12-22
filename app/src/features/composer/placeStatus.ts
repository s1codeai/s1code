import { computed, type Accessor } from "nsh";
import { t } from "nsh/i18n";
import { moment, watch } from "../../lib/reactive";
import { connectionDetail } from "../../shared/connection";
import { environmentName } from "../../shared/names";
import { recovering } from "../../store/recovery";
import { environmentOf, isInterrupted, isOnline } from "../../store/session";
import type { UpdateProgress } from "../../store/types";
import { updateMachine } from "../../store/updates";
import { isNarrow } from "../../ui/layout";
import { DONE_MS } from "../../ui/NoticeChips";
import { canRetry, retry } from "../environments/actions";
import { updateAction } from "../updates/actions";
import { progressText, updateFailure } from "../updates/presentation";
import { visibleUpdateRun } from "../updates/progress";

export type PlaceStatus = {
  state: "updating" | "offline" | "failed" | "done";
  text: string;
  percent?: number;
  tip?: string;
  updateCard?: boolean;
  onPress?: () => void;
};

type Step = "updating" | "failed" | undefined;

const steps: Record<UpdateProgress, Step> = {
  waiting: undefined, ready: undefined, downloading: "updating", restarting: "updating", done: undefined, failed: "failed",
};

const clause = (text: string) => text.replace(/[.。…]+$/, "");

export function placeStatus(envId: () => string | undefined, identity: () => unknown): Accessor<PlaceStatus | undefined> {
  const machine = () => {
    const id = envId();
    return id ? updateMachine(id) : undefined;
  };
  const step = (): Step => {
    const progress = machine()?.progress;
    return progress ? steps[progress] : undefined;
  };
  const down = computed(() => {
    const id = envId();
    if (id === undefined || !isInterrupted(id)) return false;
    const connection = environmentOf(id)?.connection;
    return connection === undefined || !recovering[connection];
  });
  const done = moment<string>(DONE_MS);
  let last = { identity: identity(), step: step(), down: down() };
  watch(() => ({ identity: identity(), step: step(), down: down() }), (next) => {
    const before = last;
    last = next;
    if (next.identity !== before.identity || next.step || next.down) done.clear();
    else if (before.step === "updating") done.show(progressText("done"));
    else if (before.down && isOnline(envId() ?? "")) done.show(t("env.back"));
  });
  const reason = () => {
    const failure = machine()?.failure;
    return failure ? updateFailure(failure) : undefined;
  };
  const offline = (id: string): PlaceStatus => {
    const env = environmentOf(id);
    const detail = t("env.notice", { name: environmentName(env, id), state: clause(connectionDetail(env)) });
    const failure = step() === "failed" ? reason() : undefined;
    return {
      state: "offline",
      text: t("place.offline"),
      tip: failure ? `${detail} ${t("updates.lastFailed", { reason: clause(failure) })}` : detail,
      onPress: env && canRetry(env) ? () => retry(env) : undefined,
    };
  };
  return () => {
    const id = envId();
    if (!id) return undefined;
    const current = machine();
    const updateCard = visibleUpdateRun()?.machines.some((row) => row.envId === id);
    if (current?.progress && step() === "updating") {
      const percent = current.progress === "downloading" ? current.percent ?? undefined : undefined;
      const text = current.progress === "restarting" ? t("place.restarting") : t("place.updating");
      return { state: "updating", text, percent, updateCard };
    }
    if (down()) return offline(id);
    const finished = done.value();
    if (finished) return { state: "done", text: finished };
    if (step() !== "failed" || !updateCard) return undefined;
    const retryRun = visibleUpdateRun()?.failed && !isNarrow() ? updateAction().press : undefined;
    return { state: "failed", text: progressText("failed"), updateCard, onPress: retryRun };
  };
}
