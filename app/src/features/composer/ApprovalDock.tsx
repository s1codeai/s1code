import { Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { threads, isOnline } from "../../store/session";
import { resolveApproval } from "../../store/threads";
import type { ApprovalView, Decision } from "../../store/types";
import { Button } from "../../ui/Button";
import { Glyph } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import { composerOverhang } from "../../ui/layout";
import { Txt } from "../../ui/Txt";
import { reportAsync } from "../../shared/feedback";
import { agentName } from "../../shared/names";
import { scopedTestId, ThreadScopeContext } from "../thread/scope";
import { approvalIcon, approvalRequest, approvalSubject } from "./approvalText";
import { Frame } from "./Frame";

export type ApprovalDockProps = {
  approval: ApprovalView;
};

export function ApprovalDock(props: ApprovalDockProps) {
  const threadScope = ThreadScopeContext();
  const deciding = signal<string | null>(null);
  const thread = () => threads().find((candidate) => candidate.threadId === props.approval.threadId && candidate.envId === props.approval.envId);
  const agent = () => agentName(thread()?.agentId ?? "", props.approval.envId);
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
      <Frame kind="dock-flush" testID={scopedTestId(threadScope, "approval-dock")}>
        <View class="min-h-9 flex-row items-center gap-2 px-3 pt-1">
          <Glyph kind="warning" />
          <Txt testID={scopedTestId(threadScope, "approval-request")} weight="medium" grow>{approvalRequest(props.approval, agent())}</Txt>
          <If when={sourceTitle()}>
            {(title) => <View class="max-w-[40%] shrink"><Txt size="small" tone="3" lines={1}>{title()}</Txt></View>}
          </If>
        </View>
        <Scroll testID="approval-details" class="max-h-[120px]" contentClass="px-3 pb-2.5">
          <View class="min-w-0 flex-row items-start gap-2">
            <View class="h-[19px] w-3.5 shrink-0 items-center justify-center"><Icon name={approvalIcon(props.approval)} size={14} tone="3" /></View>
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
          <View class="px-3 pb-2 pl-[34px]"><Txt size="small" tone="warning" testID="approval-offline">{t("approval.afterReconnect")}</Txt></View>
        </If>
        <View class="flex-row items-center gap-1.5 border-t border-line-1 p-1.5">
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
          <Button variant="solid" label={t("approval.allowOnce")} disabled={locked()} onPress={() => decide("allowOnce")} testID="approval-once" />
        </View>
      </Frame>
    </View>
  );
}
