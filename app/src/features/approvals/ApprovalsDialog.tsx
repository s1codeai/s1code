import { View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { approvals, openThread } from "../../store/client";
import { Dialog } from "../../ui/Dialog";
import { Txt } from "../../ui/Txt";
import { ApprovalDock } from "../composer/ApprovalDock";
import { approvalsOpen, setApprovalsOpen } from "../shell/state";

export function ApprovalsDialog() {
  const list = () => approvals();
  return (
    <Dialog
      testID="approvals-dialog"
      open={approvalsOpen()}
      wide
      title={t("approvals.title")}
      aside={list().length > 0 ? tn("approvals.waiting", list().length) : undefined}
      closeLabel={t("common.close")}
      onOpenChange={setApprovalsOpen}
    >
      <If
        when={list().length > 0}
        else={
          <View class="items-center py-[26px]">
            <Txt tone="3">{t("approvals.empty")}</Txt>
          </View>
        }
      >
        <View class="gap-2 pb-1">
          <Each of={list()} key={(approval) => approval.requestId}>
            {(approval) => (
              <ApprovalDock
                approval={approval()}
                showSource
                onOpen={() => {
                  openThread(approval().threadId, approval().envId);
                  setApprovalsOpen(false);
                }}
              />
            )}
          </Each>
        </View>
      </If>
    </Dialog>
  );
}
