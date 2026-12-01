import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Txt } from "../../ui/Txt";

export type ConfirmRequest = { title: string; body: string; action: string; destructive?: boolean };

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
  return (
    <Dialog
      testID="confirm-dialog"
      open={pending() !== null}
      title={pending()?.title ?? ""}
      closeLabel={t("common.close")}
      onOpenChange={(open) => {
        if (!open) settle(false);
      }}
    >
      <View class="gap-4 px-1.5 pb-1">
        <Txt tone="2">{pending()?.body ?? ""}</Txt>
        <View class="flex-row justify-end gap-2">
          <Button variant="outline" label={t("common.cancel")} onPress={() => settle(false)} testID="confirm-cancel" />
          <Button
            variant={pending()?.destructive ? "danger" : "solid"}
            label={pending()?.action ?? ""}
            onPress={() => settle(true)}
            testID="confirm-accept"
          />
        </View>
      </View>
    </Dialog>
  );
}
