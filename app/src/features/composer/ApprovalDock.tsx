import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { environmentOf, resolveApproval, threads, type ApprovalView, type Decision } from "../../store/client";
import { Button } from "../../ui/Button";
import { Frame } from "../../ui/Frame";
import { Glyph } from "../../ui/Glyph";
import { isNarrow } from "../../ui/layout";
import { Txt } from "../../ui/Txt";
import { reportAsync } from "../shell/feedback";
import { agentName } from "../shell/names";
import { approvalRequest, approvalSubject } from "./approvalText";

export type ApprovalDockProps = {
  approval: ApprovalView;
};

export function ApprovalDock(props: ApprovalDockProps) {
  const deciding = signal<string | null>(null);
  const thread = () => threads().find((candidate) => candidate.threadId === props.approval.threadId);
  const agent = () => agentName(thread()?.agentId ?? "");
  const scope = () => (props.approval.action === "delete" ? null : (props.approval.scopeLabel ?? null));
  const reachable = () => environmentOf(props.approval.envId)?.connection === "online";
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
    <Frame kind="dock" testID="approval-dock">
      <View class="min-w-0 flex-row items-center gap-[7px]">
        <Glyph kind="warning" />
        <Txt weight="medium" lines={1} shrink testID="approval-request">
          {approvalRequest(props.approval, agent())}
        </Txt>
        <If
          when={reachable()}
          else={
            <Txt tone="warning" lines={1} grow testID="approval-offline">
              {t("approval.afterReconnect")}
            </Txt>
          }
        >
          <Txt tone="3" lines={1} grow>
            {thread()?.title ?? ""}
          </Txt>
        </If>
      </View>
      <View class="my-2">
        <Frame kind="code">
          <View class="flex-row gap-[7px]">
            <If when={props.approval.command ? props.approval.cwd : undefined}>
              {(cwd) => (
                <Txt size="code" tone="4">
                  {t("approval.cwdPrompt", { cwd: cwd() })}
                </Txt>
              )}
            </If>
            <Txt size="code" tone="1" shrink testID="approval-command">
              {approvalSubject(props.approval)}
            </Txt>
          </View>
        </Frame>
      </View>
      <View class="flex-row flex-wrap items-center justify-end gap-1">
        <Button label={t("approval.deny")} disabled={locked()} onPress={() => decide("deny")} testID="approval-deny" />
        <If when={scope()}>
          {(label) => (
            <Button
              label={isNarrow() ? t("approval.allowSessionShort") : t("approval.allowSession", { scope: label() })}
              disabled={locked()}
              onPress={() => decide("allowSession")}
              testID="approval-session"
            />
          )}
        </If>
        <Button variant="solid" label={t("approval.allowOnce")} disabled={locked()} onPress={() => decide("allowOnce")} testID="approval-once" />
      </View>
    </Frame>
  );
}
