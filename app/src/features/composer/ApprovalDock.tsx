import { View } from "nsh";
import { t } from "nsh/i18n";
import { resolveApproval, threads, type ApprovalView, type Decision } from "../../store/client";
import { Button } from "../../ui/Button";
import { Frame } from "../../ui/Frame";
import { Glyph } from "../../ui/Glyph";
import { isNarrow } from "../../ui/layout";
import { showToast } from "../../ui/Toast";
import { Txt } from "../../ui/Txt";
import { environmentName } from "../sidebar/Sidebar";
import { localEnvironment } from "../../store/client";
import { failureText } from "../shell/failures";

function request(approval: ApprovalView, agent: string): string {
  switch (approval.action) {
    case "execute":
      return t("approval.run", { agent });
    case "delete":
      return t("approval.delete", { agent });
    case "edit":
    case "create":
    case "move":
      return t("approval.edit", { agent });
    case "fetch":
      return t("approval.fetch", { agent });
    default:
      return t("approval.generic", { agent });
  }
}

function subject(approval: ApprovalView): string {
  return approval.command ?? approval.path ?? approval.title ?? approval.action;
}

export type ApprovalDockProps = {
  approval: ApprovalView;
  showSource?: boolean;
  onOpen?: () => void;
};

export function ApprovalDock(props: ApprovalDockProps) {
  const thread = () => threads().find((candidate) => candidate.threadId === props.approval.threadId);
  const agent = () => thread()?.agentId ?? "";
  const scope = () => (props.approval.action === "delete" ? null : (props.approval.scopeLabel ?? null));
  const decide = (decision: Decision) => {
    resolveApproval(props.approval, decision)
      .then((result) => {
        if (!result.ok) showToast(() => failureText(result.code));
      })
      .catch(() => showToast(() => failureText(null)));
  };
  return (
    <Frame kind="dock" testID="approval-dock">
      <View class="min-w-0 flex-row items-center gap-[7px]">
        <Glyph kind="warning" />
        <Txt weight="medium" lines={1} shrink testID="approval-request">
          {request(props.approval, agent())}
        </Txt>
        <Txt tone="3" lines={1} grow>
          {props.showSource
            ? t("approval.sourceWithEnv", { env: environmentName(localEnvironment()), thread: thread()?.title ?? "" })
            : (thread()?.title ?? "")}
        </Txt>
        <If when={props.onOpen}>
          {(open) => <Button label={t("approval.open")} onPress={() => open()()} testID="approval-open" />}
        </If>
      </View>
      <View class="my-2">
        <Frame kind="code">
          <View class="flex-row gap-[7px]">
            <If when={props.approval.cwd}>
              {(cwd) => (
                <Txt size="code" tone="4">
                  {t("approval.cwdPrompt", { cwd: cwd() })}
                </Txt>
              )}
            </If>
            <Txt size="code" tone="1" shrink testID="approval-command">
              {subject(props.approval)}
            </Txt>
          </View>
        </Frame>
      </View>
      <View class="flex-row flex-wrap items-center justify-end gap-1">
        <Button label={t("approval.deny")} onPress={() => decide("deny")} testID="approval-deny" />
        <If when={scope()}>
          {(label) => (
            <Button
              label={isNarrow() ? t("approval.allowSessionShort") : t("approval.allowSession", { scope: label() })}
              onPress={() => decide("allow_session")}
              testID="approval-session"
            />
          )}
        </If>
        <Button variant="solid" label={t("approval.allowOnce")} onPress={() => decide("allow_once")} testID="approval-once" />
      </View>
    </Frame>
  );
}
