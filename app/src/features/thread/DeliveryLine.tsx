import { View } from "nsh";
import { t } from "nsh/i18n";
import { sustained } from "../../lib/reactive";
import { isOnline } from "../../store/session";
import { retryMessage, withdrawMessage } from "../../store/threads";
import type { ActionResult, Delivery, ItemView, ThreadRef } from "../../store/types";
import { uploadPercent, watchUploads } from "../../store/uploads";
import { draftsChanged, uploadFailure } from "../../shared/drafts";
import { failureText } from "../../shared/failures";
import { report } from "../../shared/feedback";
import { Button } from "../../ui/Button";
import { Txt } from "../../ui/Txt";
import { armFresh } from "../composer/fresh";
import { scopedTestId, ThreadScopeContext } from "./scope";

export const ROUTINE_DELAY_MS = 800;

const behaviour: Record<Delivery, { stuck: boolean; retry: boolean; restore: boolean }> = {
  waiting: { stuck: false, retry: false, restore: true },
  uploading: { stuck: false, retry: false, restore: true },
  uploadFailed: { stuck: true, retry: true, restore: true },
  sending: { stuck: false, retry: false, restore: false },
  accepted: { stuck: false, retry: false, restore: false },
  unconfirmed: { stuck: true, retry: true, restore: false },
  rejected: { stuck: true, retry: true, restore: true },
};

function takeBack(thread: ThreadRef, itemId: string) {
  const { result, freshContext } = withdrawMessage(thread, itemId);
  if (freshContext) armFresh(thread.threadId);
  return result;
}

export function DeliveryLine(props: { item: ItemView & { delivery: Delivery } }) {
  const scope = ThreadScopeContext();
  const state = () => behaviour[props.item.delivery];
  const uploads = watchUploads(() => props.item.attachments.map((file) => file.id));
  const routine = sustained(() => !state().stuck, ROUTINE_DELAY_MS, () => props.item.updatedAt);
  const online = () => isOnline(scope.envId() ?? "");
  const retryable = () => state().retry && (online() || props.item.delivery !== "unconfirmed");
  const progress = () => {
    const percent = uploadPercent(Object.values(uploads()));
    if (percent === null) return t("delivery.uploading");
    return percent < 100 ? t("delivery.uploadingPercent", { percent }) : t("delivery.sending");
  };
  const turn = () => scope.thread()?.configuring ? t("delivery.sending") : t("delivery.waiting");
  const uploadProblem = () => {
    for (const file of props.item.attachments) {
      const upload = uploads()[file.id];
      if (upload?.stage === "failed") return uploadFailure(upload, file.name);
    }
    return t("delivery.rejected");
  };
  const texts: Record<Delivery, () => string> = {
    waiting: () => (online() ? turn() : t("delivery.offline")),
    uploading: () => (online() ? progress() : t("delivery.offline")),
    uploadFailed: uploadProblem,
    sending: () => (online() ? t("delivery.sending") : t("delivery.offline")),
    accepted: () => t("delivery.accepted"),
    unconfirmed: () => t("delivery.unconfirmed"),
    rejected: () => t("delivery.rejectedBecause", { reason: failureText(props.item.failure, props.item.failureDetail) }),
  };
  const act = (run: (thread: ThreadRef, itemId: string) => ActionResult) => {
    const envId = scope.envId();
    const threadId = scope.threadId();
    if (!envId || !threadId) return;
    const result = run({ envId, threadId }, props.item.itemId);
    if (result.ok) draftsChanged();
    else report(result);
  };
  return (
    <If when={state().stuck || routine()}>
      <View
        class="min-h-6 max-w-full flex-row flex-wrap items-center justify-end gap-1.5"
        classList={{ "-mr-2": retryable() || state().restore }}
        testID={scopedTestId(scope, `delivery-${props.item.itemId}`)}
      >
        <Txt size="small" shrink tabular tone={state().stuck ? "warning" : "3"}>{texts[props.item.delivery]()}</Txt>
        <If when={retryable()}>
          <Button size="small" variant="ghost" label={t("delivery.retry")} onPress={() => act(retryMessage)} />
        </If>
        <If when={state().restore}>
          <Button size="small" variant="ghost" label={t("delivery.restore")} onPress={() => act(takeBack)} />
        </If>
      </View>
    </If>
  );
}
