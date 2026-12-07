import { Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { threads, isOnline } from "../../store/session";
import { resolveApproval } from "../../store/threads";
import type { ApprovalView, Decision } from "../../store/types";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { composerOverhang } from "../../ui/layout";
import { ReviewPanel } from "../../ui/ReviewPanel";
import { Txt } from "../../ui/Txt";
import { reportAsync } from "../../shared/feedback";
import { agentName } from "../../shared/names";
import { scopedTestId, ThreadScopeContext } from "../thread/scope";
import { approvalIcon, approvalRequest, approvalSubject } from "./approvalText";

export type ApprovalDockProps = {
  approval: ApprovalView;
};

export function ApprovalDock(props: ApprovalDockProps) {
  const threadScope = ThreadScopeContext();
  const deciding = signal<string | null>(null);
  const thread = () => threads().find((candidate) => candidate.threadId === props.approval.threadId);
  const agent = () => agentName(thread()?.agentId ?? "");
  const sourceTitle = () => props.approval.threadId !== threadScope.threadId() ? thread()?.title : undefined;
  const scope = () => props.approval.scopeLabel ?? "";
  const extendedScope = () => props.approval.offersSession && (scope().length > 24 || scope().includes("\n"));
  const sessionLabel = () => scope() ? t("approval.allowSession", { scope: scope() }) : t("approval.allowSessionShort");
  const reachable = () => isOnline(props.approval.envId);
  const locked = () => !reachable() || deciding() === props.approval.requestId;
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
    <View class="w-full" style={{ paddingHorizontal: composerOverhang }}>
      <ReviewPanel
        testID={scopedTestId(threadScope, "approval-dock")}
        titleTestID={scopedTestId(threadScope, "approval-request")}
        title={approvalRequest(props.approval, agent())}
        trailing={
          <If when={sourceTitle()}>
            {(title) => <View class="max-w-[40%] shrink"><Txt size="small" tone="3" lines={1}>{title()}</Txt></View>}
          </If>
        }
      >
        <Scroll testID="approval-details" class="max-h-[120px]" contentClass="px-[7px] py-1">
          <View class="min-w-0 flex-row items-start gap-2">
            <View class="h-[19px] shrink-0 items-center justify-center"><Icon name={approvalIcon(props.approval)} size={14} tone="3" /></View>
            <View class="min-w-0 flex-1 gap-1">
              <Txt size={props.approval.command || props.approval.path ? "code" : "ui"} testID="approval-command">
                {approvalSubject(props.approval)}
              </Txt>
              <If when={props.approval.cwd}>
                {(cwd) => <Txt size="small" tone="3">{t("approval.directory", { cwd: cwd() })}</Txt>}
              </If>
              <If when={extendedScope()}>
                <Txt size="small" tone="2">{t("approval.sessionScope", { scope: scope() })}</Txt>
              </If>
            </View>
          </View>
        </Scroll>
        <If when={!reachable()}>
          <View class="px-[7px] py-1"><Txt size="small" tone="warning" testID="approval-offline">{t("approval.afterReconnect")}</Txt></View>
        </If>
        <View class="mt-1 flex-row items-center gap-1 border-t border-line-1 px-0.5 pt-1">
          <Button label={t("approval.deny")} disabled={locked()} onPress={() => decide("deny")} testID="approval-deny" />
          <View class="min-w-0 flex-1 flex-row items-center justify-end">
            <If when={props.approval.offersSession}>
              <Button
                wrap
                label={extendedScope() ? t("approval.allowSessionShort") : sessionLabel()}
                accessibilityLabel={sessionLabel()}
                disabled={locked()}
                onPress={() => decide("allowSession")}
                testID="approval-session"
              />
            </If>
          </View>
          <Button variant="outline" label={t("approval.allowOnce")} disabled={locked()} onPress={() => decide("allowOnce")} testID="approval-once" />
        </View>
      </ReviewPanel>
    </View>
  );
}
