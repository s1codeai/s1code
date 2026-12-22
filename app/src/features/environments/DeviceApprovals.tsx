import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { failureText } from "../../shared/failures";
import { environmentName } from "../../shared/names";
import { approveConnectDevice, connectHost, denyConnectDevice, waitConnectHost } from "../../store/connect";
import { environmentOf, environments, hasPermission } from "../../store/session";
import type { ConnectDeviceView, ConnectHostView } from "../../store/types";
import { Button } from "../../ui/Button";
import { corner } from "../../ui/control";
import { raised } from "../../ui/styles";
import { pressedSlot } from "../../ui/failure";
import { report } from "../../shared/feedback";
import { Txt } from "../../ui/Txt";
import { openMachine } from "../settings/navigation";

type Request = { envId: string; device: ConnectDeviceView };

const hosts = signal<Record<string, ConnectHostView>>({});
const dismissed = signal<Set<string>>(new Set());

function follow(envId: string): () => void {
  const state = { live: true };
  const store = (view: ConnectHostView) => {
    if (state.live) hosts.update((current) => ({ ...current, [envId]: view }));
  };
  const run = async () => {
    let view = await connectHost(envId);
    while (state.live && !view.error && view.revision) {
      store(view);
      view = await waitConnectHost(envId, view.revision);
    }
    if (state.live && !view.error) store(view);
  };
  run().catch(() => {});
  return () => {
    state.live = false;
    hosts.update((current) => {
      const { [envId]: _, ...rest } = current;
      return rest;
    });
  };
}

const onlineIds = () => environments()
  .filter((env) => hasPermission(env.envId, "relayRead") && (!env.permissions?.level || env.permissions.accessWrite))
  .map((env) => env.envId).sort().join("\n");

const requests = (): Request[] =>
  Object.entries(hosts()).flatMap(([envId, view]) =>
    view.canManageDevices
      ? view.devices.filter((device) => device.state === "pending" && !dismissed().has(`${envId}:${device.key}`)).map((device) => ({ envId, device }))
      : []);

export function DeviceApprovalHost() {
  watch(onlineIds, (ids) => {
    const stops = ids ? ids.split("\n").map(follow) : [];
    return () => stops.forEach((stop) => stop());
  });
  const first = () => requests()[0];
  const decide = (request: Request, pending: Promise<ConnectHostView>) => {
    const slot = pressedSlot();
    pending.then((view) => {
      if (view.error) report({ ok: false, code: view.error }, failureText, slot);
      else hosts.update((current) => ({ ...current, [request.envId]: view }));
    }).catch(() => report({ ok: false }, failureText, slot));
  };
  const review = (request: Request) => {
    dismissed.update((current) => new Set([...current, `${request.envId}:${request.device.key}`]));
    openMachine(request.envId);
  };
  return (
    <If when={first()}>
      {(request) => {
        const envName = () => {
          const env = environmentOf(request().envId);
          return env ? environmentName(env) : request().envId;
        };
        const name = () => request().device.label ?? t("connect.device.unnamed");
        return (
          <View testID="connect-approval-prompt" class={`absolute bottom-4 right-4 z-20 w-85 gap-2 p-3 shadow-lg ${corner.card} ${raised}`}>
            <Txt weight="medium">{t("connect.approval.title", { env: envName() })}</Txt>
            <Txt size="small" tone="3">
              {request().device.verificationCode
                ? t("connect.approval.body", { device: name(), code: request().device.verificationCode ?? "" })
                : name()}
            </Txt>
            <View class="flex-row items-center justify-end gap-2">
              <Button label={t("connect.approval.review")} onPress={() => review(request())} testID="connect-approval-review" />
              <Button label={t("connect.device.deny")} onPress={() => decide(request(), denyConnectDevice(request().envId, request().device.key))} testID="connect-approval-deny" />
              <Button variant="solid" label={t("connect.device.approve")} onPress={() => decide(request(), approveConnectDevice(request().envId, request().device.key))} testID="connect-approval-approve" />
            </View>
          </View>
        );
      }}
    </If>
  );
}
