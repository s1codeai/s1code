import { signal, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { Txt } from "../../ui/Txt";

export type ConfirmRequest = {
  title: string;
  target: { icon: "chat" | "folder"; name: string };
  body: string;
  action: string;
  destructive?: boolean;
};

type Pending = ConfirmRequest & { resolve: (ok: boolean) => void };

const pending = signal<Pending | null>(null);

export function askConfirm(request: ConfirmRequest): Promise<boolean> {
  pending()?.resolve(false);
  return new Promise((resolve) => pending.set({ ...request, resolve }));
}

export async function confirmIf(enabled: boolean, request: ConfirmRequest): Promise<boolean> {
  return enabled ? askConfirm(request) : true;
}

function settle(ok: boolean) {
  const current = pending();
  pending.set(null);
  current?.resolve(ok);
}

export function ConfirmHost() {
  let cancel: ViewRef | undefined;
  return (
    <Dialog
      testID="confirm-dialog"
      open={pending() !== null}
      title={pending()?.title ?? ""}
      closeLabel={t("common.close")}
      onOpen={() => cancel?.focus()}
      onOpenChange={(open) => {
        if (!open) settle(false);
      }}
      actions={
        <>
          <Button buttonRef={(button) => { cancel = button; }} label={t("common.cancel")} onPress={() => settle(false)} testID="confirm-cancel" />
          <Button
            variant={pending()?.destructive ? "danger" : "solid"}
            label={pending()?.action ?? ""}
            onPress={() => settle(true)}
            testID="confirm-accept"
          />
        </>
      }
    >
      <If when={pending()}>
        {(request) => (
          <View class="flex-row items-start gap-2">
            <View class="h-5 w-4 shrink-0 items-center justify-center">
              <Icon name={request().target.icon} size={16} tone="3" />
            </View>
            <View class="min-w-0 flex-1 gap-1">
              <Txt testID="confirm-target" size="title" weight="medium">{request().target.name}</Txt>
              <Txt testID="confirm-consequence" tone="3">{request().body}</Txt>
            </View>
          </View>
        )}
      </If>
    </Dialog>
  );
}
