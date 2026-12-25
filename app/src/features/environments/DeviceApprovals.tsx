import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { failureText } from "../../shared/failures";
import { machineName } from "../../shared/names";
import { approveConnectDevice, changingConnectDevice, connectHosts, denyConnectDevice, watchConnectHosts } from "../../store/connect";
import { environmentOf } from "../../store/session";
import type { ConnectDeviceView } from "../../store/types";
import { Button } from "../../ui/Button";
import { corner } from "../../ui/control";
import { raised } from "../../ui/styles";
import { pressedSlot } from "../../ui/failure";
import { report } from "../../shared/feedback";
import { Txt } from "../../ui/Txt";
import { openMachine } from "../settings/navigation";

type Request = { envId: string; device: ConnectDeviceView };

const requestId = ({ envId, device }: Request) => JSON.stringify([envId, device.key, device.requestedAt]);

export function DeviceApprovalHost() {
  watchConnectHosts();
  const dismissed = signal(new Set<string>());
  const requests = computed(() => Object.entries(connectHosts()).flatMap(([envId, view]) =>
    view.canManageDevices
      ? view.devices.filter((device) => device.state === "pending").map((device) => ({ envId, device }))
      : []));
  watch(requests, (pending) => {
    if (!dismissed().size) return;
    const active = new Set(pending.map(requestId));
    dismissed.update((keys) => new Set([...keys].filter((key) => active.has(key))));
  });
  const first = () => requests().find((request) => !dismissed().has(requestId(request)));
  const decide = task(async (request: Request, approve: boolean) => {
    const slot = pressedSlot();
    const answer = approve ? approveConnectDevice : denyConnectDevice;
    const view = await answer(request.envId, request.device.key).catch(() => null);
    if (!view || view.error) report({ ok: false, code: view?.error }, failureText, slot);
  });
  const review = (request: Request) => {
    dismissed.update((keys) => new Set(keys).add(requestId(request)));
    openMachine(request.envId);
  };
  return (
    <If when={first()}>
      {(request) => {
        const action = () => changingConnectDevice(request().envId, request().device.key);
        const busy = () => decide.busy() || action() !== undefined;
        const envName = () => {
          const env = environmentOf(request().envId);
          return env ? machineName(env) : request().envId;
        };
        const name = () => request().device.label ?? t("connect.device.unnamed");
        return (
          <View testID="connect-approval-prompt" class={`absolute bottom-4 right-4 z-20 w-85 max-w-[90%] gap-2 p-3 shadow-lg ${corner.card} ${raised}`}>
            <Txt weight="medium">{t("connect.approval.title", { env: envName() })}</Txt>
            <Txt size="small" tone="3">
              {request().device.verificationCode
                ? t("connect.approval.body", { device: name(), code: request().device.verificationCode ?? "" })
                : name()}
            </Txt>
            <View class="flex-row flex-wrap items-center justify-end gap-2">
              <Button label={t("connect.approval.review")} disabled={busy()} onPress={() => review(request())} testID="connect-approval-review" />
              <Button label={t("connect.device.deny")} disabled={busy()} busy={action() === "deny"} onPress={() => void decide(request(), false)} testID="connect-approval-deny" />
              <Button variant="solid" label={t("connect.device.approve")} disabled={busy()} busy={action() === "approve"} onPress={() => void decide(request(), true)} testID="connect-approval-approve" />
            </View>
          </View>
        );
      }}
    </If>
  );
}
