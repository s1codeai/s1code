import { resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { joinDots } from "../../i18n/format";
import { task, watch } from "../../lib/reactive";
import { failureText } from "../../shared/failures";
import { matchesMachine } from "../../shared/machineSearch";
import { environmentName } from "../../shared/names";
import { answerLinkRequest, hostAccess, peerLinks } from "../../store/environments";
import { environmentOf, environments, hasPermission, hostKey } from "../../store/session";
import type { LinkRequestView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { errorStatus, StatusLine } from "../../ui/Status";
import { panel } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { accessLabels, LinkDialog, linkQuietly, problems } from "../environments/LinkedMachines";
import { scopedTestId, ThreadScopeContext } from "./scope";

function status(item: LinkRequestView, name: string) {
  switch (item.decision) {
    case "pending": return t("peer.requested", { name });
    case "linked": return t("peer.linked", { name, target: item.label ?? item.environmentId ?? t("env.remote") });
    case "cancelled": return t("peer.cancelled");
    case "declined": return t("peer.declined");
    case "failed": return item.failure ? problems[item.failure]() : t("peer.unknown");
  }
}

export function LinkCard(props: { itemId: string }) {
  const scope = ThreadScopeContext();
  const card = () => scope.item(props.itemId)?.linkRequest;
  const host = () => environmentOf(scope.envId() ?? "");
  const pending = () => card()?.decision === "pending";
  const permitted = () => {
    const id = scope.envId();
    return !!id && hasPermission(id, "operate") && hasPermission(id, "accessWrite");
  };
  const choosing = signal(false);
  const error = signal<string | null>(null);
  const links = resource(() => choosing() && pending() && permitted() && scope.envId(), (id) => peerLinks(id));
  const declining = signal(false);
  const resolve = task(async (target: string | null) => {
    declining.set(target === null);
    const thread = scope.threadId();
    const env = scope.envId();
    if (!pending() || !permitted() || !thread || !env) return;
    choosing.set(false);
    error.set(null);
    const result = await answerLinkRequest(env, thread, props.itemId, target);
    if (!result.ok) error.set(failureText(result.code));
  });
  const asked = () => {
    const item = card();
    if (item?.environmentId) return hostKey(item.environmentId);
    const hint = item?.hint?.trim();
    const named = hint ? environments().filter((env) => env.envId !== scope.envId() && matchesMachine(hint, environmentName(env), env.advertisedLabel)) : [];
    return named.length === 1 ? named[0]?.envId : undefined;
  };
  const wanted = () => {
    const id = asked();
    return id && pending() && permitted() && environmentOf(id)?.connection === "online" && hasPermission(id, "accessWrite") ? id : undefined;
  };
  const allowed = task(async (target: string) => {
    const source = scope.envId();
    const access = card()?.access === "readOnly" ? "readOnly" : "approvalRequired";
    if (!source || (await hostAccess(target)).agents !== "allow") return;
    const result = await linkQuietly(source, target, access, false);
    if (result !== "ask" && result.environmentId && !result.error) await resolve(result.environmentId);
  });
  watch(wanted, (target) => { if (target) void allowed(target); });
  const message = () => {
    if (error()) return error();
    if (!pending()) return null;
    if (!permitted()) return t("peer.noPermission");
    if (choosing() && links()?.error) return failureText(links()?.error);
    return null;
  };
  const description = (item: LinkRequestView) => joinDots([
    pending() ? item.hint ?? item.address : null,
    item.access ? accessLabels[item.access]() : null,
  ].filter((text): text is string => !!text));
  return (
    <If when={card()}>
      {(item) => (
        <View class={`w-full gap-2 px-3 py-3 ${panel}`} testID={scopedTestId(scope, `link-card-${props.itemId}`)}>
          <View class="min-w-0 flex-row items-center gap-2">
            <Icon name="laptop" size={16} tone="3" />
            <Txt weight="medium" shrink>{status(item(), environmentName(host()))}</Txt>
          </View>
          <If when={description(item())}>{(text) => <Txt size="small" tone="2">{text()}</Txt>}</If>
          <If when={item().reason}>{(reason) => <Txt size="small" tone="3">{reason()}</Txt>}</If>
          <StatusLine status={errorStatus(message())} multiline />
          <If when={pending() && permitted()}>
            <View class="flex-row flex-wrap justify-end gap-2">
              <Button testID="link-request-decline" label={t("secret.decline")} busy={resolve.busy() && declining()} disabled={resolve.busy() || allowed.busy()} onPress={() => void resolve(null)} />
              <Button testID="link-request-choose" variant="solid" label={t("peer.choose")} busy={allowed.busy() || (resolve.busy() && !declining()) || (choosing() && links.loading())}
                disabled={resolve.busy() || allowed.busy() || links.loading()} onPress={() => { error.set(null); choosing.set(true); }} />
            </View>
            <If when={choosing() && !links.loading() && links()?.supported && !links()?.error ? host() : undefined}>
              {(env) => <LinkDialog env={env()} links={links()?.links ?? []} initial={item().environmentId ?? asked()}
                request={item()} close={() => choosing.set(false)} linked={(_, target) => void resolve(target)} />}
            </If>
          </If>
        </View>
      )}
    </If>
  );
}
