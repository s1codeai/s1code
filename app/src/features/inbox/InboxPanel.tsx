import { Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { approvals, environmentOf, openThread, resolveApproval, threads, type ApprovalView, type Decision } from "../../store/client";
import { Button } from "../../ui/Button";
import { Glyph } from "../../ui/Glyph";
import { isNarrow } from "../../ui/layout";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { approvalRequest, approvalSubject } from "../composer/approvalText";
import { reportAsync } from "../shell/feedback";
import { agentName, environmentName } from "../shell/names";
import { setInboxOpen } from "../shell/state";

type InboxEntry = { approval: ApprovalView; index: number };
type InboxGroup = { envId: string; label: string; items: InboxEntry[] };

function Entry(props: { approval: ApprovalView; index: number }) {
  const deciding = signal<string | null>(null);
  const thread = () => threads().find((candidate) => candidate.threadId === props.approval.threadId);
  const agent = () => agentName(thread()?.agentId ?? "");
  const reachable = () => environmentOf(props.approval.envId)?.connection === "online";
  const locked = () => !reachable() || deciding() === props.approval.requestId;
  const scope = () => props.approval.scopeLabel;
  const decide = (decision: Decision) => {
    const requestId = props.approval.requestId;
    if (locked()) return;
    deciding.set(requestId);
    reportAsync(
      resolveApproval(props.approval, decision).finally(() => {
        if (deciding() === requestId) deciding.set(null);
      }),
    );
  };
  return (
    <View testID={`inbox-${props.index}`} class="border-b border-line-1 py-2">
      <View class="min-w-0 flex-row items-center gap-2">
        <Glyph kind="warning" />
        <Txt weight="medium" lines={1} shrink>
          {approvalRequest(props.approval, agent())}
        </Txt>
        <If
          when={reachable()}
          else={
            <Txt tone="warning" lines={1} grow testID={`inbox-offline-${props.index}`}>
              {t("approval.afterReconnect")}
            </Txt>
          }
        >
          <Txt tone="3" lines={1} grow>
            {thread()?.title ?? props.approval.threadId}
          </Txt>
        </If>
        <Pressable
          shape="inline"
          label={t("inbox.openThread")}
          testID={`inbox-open-${props.index}`}
          onPress={() => {
            openThread(props.approval.threadId, props.approval.envId);
            setInboxOpen(false);
          }}
        >
          <Txt size="small" tone="3" hoverTone="1">
            {t("inbox.openThread")}
          </Txt>
        </Pressable>
      </View>
      <View class="mt-1">
        <Txt size="code" tone="2" testID={`inbox-command-${props.index}`}>
          {approvalSubject(props.approval)}
        </Txt>
      </View>
      <View class="mt-2 flex-row flex-wrap items-center justify-end gap-1">
        <Button label={t("approval.deny")} disabled={locked()} onPress={() => decide("deny")} testID={`inbox-deny-${props.index}`} />
        <If when={props.approval.offersSession}>
          <Button
            label={!isNarrow() && scope() ? t("approval.allowSession", { scope: scope() ?? "" }) : t("approval.allowSessionShort")}
            disabled={locked()}
            onPress={() => decide("allowSession")}
            testID={`inbox-session-${props.index}`}
          />
        </If>
        <Button variant="solid" label={t("approval.allowOnce")} disabled={locked()} onPress={() => decide("allowOnce")} testID={`inbox-once-${props.index}`} />
      </View>
    </View>
  );
}

export function InboxPanel() {
  const grouped = (): InboxGroup[] => {
    const map = new Map<string, InboxGroup>();
    let index = 0;
    for (const approval of approvals()) {
      const entry = { approval, index };
      index += 1;
      const bucket = map.get(approval.envId);
      if (bucket) {
        bucket.items.push(entry);
      } else {
        map.set(approval.envId, {
          envId: approval.envId,
          label: environmentName(environmentOf(approval.envId)),
          items: [entry],
        });
      }
    }
    return Array.from(map.values());
  };
  return (
    <View testID="inbox-panel" class="min-h-0 flex-1">
      <Scroll class="flex-1">
        <View class="w-full px-3 pb-4">
          <If
            when={grouped().length > 0}
            else={
              <View class="items-center p-6">
                <Txt tone="3" testID="inbox-empty">
                  {t("inbox.empty")}
                </Txt>
              </View>
            }
          >
            <Each of={grouped()} key={(bucket) => bucket.envId}>
              {(bucket) => (
                <View class="w-full">
                  <View class="pt-3 pb-1">
                    <Txt size="small" tone="4" testID={`inbox-group-${bucket().envId}`}>
                      {bucket().label}
                    </Txt>
                  </View>
                  <Each of={bucket().items} key={(entry) => entry.approval.requestId}>
                    {(entry) => <Entry approval={entry().approval} index={entry().index} />}
                  </Each>
                </View>
              )}
            </Each>
          </If>
        </View>
      </Scroll>
    </View>
  );
}
