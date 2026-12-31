import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../lib/reactive";
import { decideMove } from "../../store/environments";
import type { ItemStatus, MoveView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { errorStatus, StatusLine } from "../../ui/Status";
import { panel } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { openMovedThread } from "../environments/linkedView";
import { moveError, moveProblem, permitted, showMove } from "./move";
import { scopedTestId, ThreadScopeContext } from "./scope";

function headline(move: MoveView) {
  const props = { name: move.label };
  switch (move.phase) {
    case "waiting": return t("move.waiting", props);
    case "preparing": return t("move.preparing", props);
    case "sending": return t("move.sending", props);
    case "checking": return t("move.checking", props);
    case "moved": return t("move.moved", props);
    case "received": return t("move.received", props);
    case "failed": return t("move.failed", props);
  }
}

function detail(move: MoveView) {
  switch (move.phase) {
    case "waiting": return t("move.waitHint");
    case "sending":
    case "preparing": return t("move.sendingHint");
    case "checking": return t("move.checkHint");
    case "moved": return t("move.movedHint");
    case "received": return t("move.receiveHint");
    case "failed": return move.problem ? moveProblem[move.problem]() : undefined;
  }
}

export function HandoffBanner() {
  const scope = ThreadScopeContext();
  const shown = () => {
    const move = scope.thread()?.handoff;
    return move?.phase === "received" && !move.fenced ? null : move;
  };
  const canAct = () => permitted(scope.envId() ?? "");
  const error = signal<string | null>(null);
  const act = task(async (action: "adopt" | "check" | "cancel") => {
    const thread = scope.thread();
    if (!thread?.handoff || !canAct()) return;
    error.set(null);
    const result = await decideMove(thread, { action, moveId: thread.handoff.id });
    if (thread.threadId === scope.threadId() && thread.envId === scope.envId()) error.set(moveError(result));
  });
  const follow = () => {
    const thread = scope.thread();
    if (thread) openMovedThread(thread);
  };
  return <If when={shown()}>{(move) => (
    <View class={`mb-2 w-full gap-1.5 px-3 py-2.5 ${panel}`} testID={scopedTestId(scope, `move-${move().phase}`)}>
      <View class="min-w-0 flex-row items-center gap-2">
        <Icon name="laptop" size={16} tone="3" />
        <Txt weight="medium" shrink>{headline(move())}</Txt>
      </View>
      <Txt size="small" tone="2">{detail(move())}</Txt>
      <StatusLine status={errorStatus(error())} multiline />
      <View class="flex-row flex-wrap justify-end gap-2">
        <If when={move().phase === "moved"}>
          <Button testID="move-open" label={t("move.open")} variant="solid" onPress={follow} />
        </If>
        <If when={canAct()}>
          <If when={move().phase === "waiting" || move().phase === "failed"}>
            <Button testID="move-cancel" label={move().phase === "waiting" ? t("move.keep") : t("common.close")} labels={[t("move.keep"), t("common.close")]} disabled={act.busy()} onPress={() => void act("cancel")} />
          </If>
          <If when={move().phase === "checking"}>
            <Button testID="move-check" label={t("move.check")} disabled={act.busy()} onPress={() => void act("check")} />
          </If>
          <If when={move().phase === "received" && move().fenced}>
            <Button testID="move-adopt" label={t("move.adopt")} disabled={act.busy()} onPress={() => void act("adopt")} />
          </If>
          <If when={move().phase === "failed" ? scope.thread() : undefined}>
            {(thread) => <Button testID="move-retry" label={t("remote.retry")} disabled={act.busy()} onPress={() => showMove(thread(), { preferred: move().environmentId })} />}
          </If>
        </If>
      </View>
    </View>
  )}</If>;
}

function cardTitle(status: ItemStatus | undefined) {
  switch (status) {
    case "pending": return t("move.request");
    case "running": return t("move.accepted");
    case "completed": return t("move.completed");
    case "failed": return t("move.requestFailed");
    case "cancelled": return t("move.declined");
    case undefined: return "";
  }
}

export function HandoffCard(props: { itemId: string }) {
  const scope = ThreadScopeContext();
  const item = () => scope.item(props.itemId);
  const canAnswer = () => permitted(scope.envId() ?? "");
  const error = signal<string | null>(null);
  const decline = task(async () => {
    const thread = scope.thread();
    if (!thread) return;
    error.set(moveError(await decideMove(thread, { action: "decline", itemId: props.itemId })));
  });
  return <If when={item()?.handoffRequest}>{(card) => (
    <View class={`w-full gap-2 px-3 py-3 ${panel}`} testID={scopedTestId(scope, `move-card-${props.itemId}`)}>
      <View class="min-w-0 flex-row items-center gap-2">
        <Icon name="laptop" size={16} tone="3" />
        <Txt weight="medium" shrink>{cardTitle(item()?.status)}</Txt>
      </View>
      <If when={item()?.status === "pending"}>
        <If when={card().label}>{(name) => <Txt tone="2" size="small">{t("move.suggest", { name: name() })}</Txt>}</If>
        <If when={card().prompt}>{(text) => <Txt tone="2" size="small" lines={3}>{text()}</Txt>}</If>
        <StatusLine status={errorStatus(canAnswer() ? error() : t("peer.noPermission"))} multiline />
        <If when={canAnswer() ? scope.thread() : undefined}>{(thread) => (
          <View class="flex-row flex-wrap justify-end gap-2">
            <Button testID="move-decline" label={t("secret.decline")} disabled={decline.busy()} onPress={() => void decline()} />
            <Button testID="move-choose" variant="solid" label={t("peer.choose")} disabled={decline.busy()}
              onPress={() => showMove(thread(), { card: props.itemId, preferred: card().environmentId ?? undefined, instructions: card().prompt ?? undefined })} />
          </View>
        )}</If>
      </If>
    </View>
  )}</If>;
}
