import { Scroll, View } from "nsh";
import { t } from "nsh/i18n";
import { approvals, environmentOf, openThread, resolveApproval, threads, type ApprovalView } from "../../store/client";
import { Button } from "../../ui/Button";
import { Glyph } from "../../ui/Glyph";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { approvalRequest, approvalSubject } from "../composer/approvalText";
import { agentName } from "../shell/names";

function groupOf(approval: ApprovalView): string {
  return environmentOf(approval.envId)?.envId ?? approval.envId;
}

function Entry(props: { approval: ApprovalView; index: number }) {
  const thread = () => threads().find((candidate) => candidate.threadId === props.approval.threadId);
  const agent = () => agentName(thread()?.agentId ?? "");
  const offline = () => environmentOf(props.approval.envId)?.connection !== "online";
  const scope = () => (props.approval.action === "delete" ? null : (props.approval.scopeLabel ?? null));
  const decide = (decision: "deny" | "allowSession" | "allowOnce") => void resolveApproval(props.approval, decision);
  return (
    <View testID={`inbox-${props.index}`} class="border-b border-line-1 py-2">
      <View class="min-w-0 flex-row items-center gap-2">
        <Glyph kind="warning" />
        <Txt weight="medium" lines={1} shrink>
          {approvalRequest(props.approval, agent())}
        </Txt>
        <Txt tone="3" lines={1} grow>
          {thread()?.title ?? props.approval.threadId}
        </Txt>
        <Pressable
          shape="inline"
          label={t("inbox.openThread")}
          testID={`inbox-open-${props.index}`}
          onPress={() => openThread(props.approval.threadId, props.approval.envId)}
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
        <Button label={t("approval.deny")} disabled={offline()} onPress={() => decide("deny")} testID={`inbox-deny-${props.index}`} />
        <If when={scope()}>
          {(label) => (
            <Button
              label={t("approval.allowSession", { scope: label() })}
              disabled={offline()}
              onPress={() => decide("allowSession")}
              testID={`inbox-session-${props.index}`}
            />
          )}
        </If>
        <Button variant="solid" label={t("approval.allowOnce")} disabled={offline()} onPress={() => decide("allowOnce")} testID={`inbox-once-${props.index}`} />
      </View>
    </View>
  );
}

export function InboxPanel() {
  const grouped = () => {
    const map = new Map<string, { group: string; items: ApprovalView[] }>();
    for (const approval of approvals()) {
      const key = groupOf(approval);
      const bucket = map.get(key);
      if (bucket) bucket.items.push(approval);
      else map.set(key, { group: key, items: [approval] });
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
            <Each of={grouped()} key={(bucket) => bucket.group}>
              {(bucket) => (
                <View class="w-full">
                  <View class="pt-3 pb-1">
                    <Txt size="small" tone="4">
                      {bucket().group}
                    </Txt>
                  </View>
                  <Each of={bucket().items} key={(approval) => approval.requestId}>
                    {(approval) => <Entry approval={approval()} index={bucket().items.indexOf(approval())} />}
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
