import { Scroll, View } from "nsh";
import { t } from "nsh/i18n";
import { threads, isOnline } from "../../store/session";
import type { ApprovalView, Decision } from "../../store/types";
import { Button } from "../../ui/Button";
import { Glyph } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import { Tip } from "../../ui/Tip";
import { LineMark, Txt } from "../../ui/Txt";
import { agentName } from "../../shared/names";
import { scopedTestId, ThreadScopeContext } from "../thread/scope";
import { approvalIcon, approvalRequest, approvalSubject } from "./approvalText";
import { Frame } from "./Frame";
import { scrollbarTheme } from "../../ui/scrollbar";

export type ApprovalDockProps = {
  approval: ApprovalView;
  disabled: boolean;
  deciding: (decision: Decision) => boolean;
  refused: (decision: Decision) => string | undefined;
  onDecide: (decision: Decision) => void;
};

export function ApprovalDock(props: ApprovalDockProps) {
  const threadScope = ThreadScopeContext();
  const thread = () => threads().find((candidate) => candidate.threadId === props.approval.threadId && candidate.envId === props.approval.envId);
  const agent = () => agentName(thread()?.agentId ?? "", props.approval.envId);
  const sourceTitle = () => props.approval.threadId !== threadScope.threadId() ? thread()?.title : undefined;
  const scope = () => props.approval.scopeLabel ?? "";
  const offersSession = () => props.approval.action !== "delete" && props.approval.offersSession;
  const extendedScope = () => offersSession() && (scope().length > 24 || scope().includes("\n"));
  const sessionLabel = () => scope() ? t("approval.allowSession", { scope: scope() }) : t("approval.allowSessionShort");
  const reachable = () => isOnline(props.approval.envId);
  const locked = () => !reachable() || props.disabled;
  const wait = () => reachable() ? undefined : <Tip label={t("approval.afterReconnect")} placement="top" />;
  const decide = (decision: Decision) => {
    if (!locked() && (decision !== "allowSession" || offersSession())) props.onDecide(decision);
  };
  return (
    <Frame kind="dock-flush" testID={scopedTestId(threadScope, "approval-dock")}>
      <View class="min-h-9 flex-row items-center gap-2 px-3 pt-1">
        <Glyph kind="warning" />
        <Txt testID={scopedTestId(threadScope, "approval-request")} weight="medium" grow>{approvalRequest(props.approval, agent())}</Txt>
        <If when={sourceTitle()}>
          {(title) => <View class="max-w-[40%] shrink"><Txt size="small" tone="3" lines={1}>{title()}</Txt></View>}
        </If>
      </View>
      <Scroll scrollbar={scrollbarTheme} smoothWheel testID="approval-details" class="max-h-30" contentClass="px-3 pb-2.5">
        <View class="min-w-0 flex-row items-start gap-2">
          <LineMark size="code"><Icon name={approvalIcon(props.approval)} size={14} tone="3" /></LineMark>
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
      <View class="flex-row items-center gap-1.5 border-t border-line-1 p-1.75">
        <Button label={t("approval.deny")} busy={props.deciding("deny")} failed={props.refused("deny")} disabled={locked()} tooltip={wait()} onPress={() => decide("deny")} testID="approval-deny" />
        <View class="min-w-0 flex-1 flex-row items-center justify-end">
          <If when={offersSession()}>
            <Button
              wrap
              label={extendedScope() ? t("approval.allowSessionShort") : sessionLabel()}
              accessibilityLabel={sessionLabel()}
              busy={props.deciding("allowSession")}
              failed={props.refused("allowSession")}
              disabled={locked()}
              tooltip={wait()}
              onPress={() => decide("allowSession")}
              testID="approval-session"
            />
          </If>
        </View>
        <Button variant="solid" label={t("approval.allowOnce")} busy={props.deciding("allowOnce")} failed={props.refused("allowOnce")} disabled={locked()} tooltip={wait()} onPress={() => decide("allowOnce")} testID="approval-once" />
      </View>
    </Frame>
  );
}
