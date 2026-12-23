import { resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { joinDots } from "../../i18n/format";
import { task } from "../../lib/reactive";
import { failureText } from "../../shared/failures";
import { environmentName } from "../../shared/names";
import { answerLinkRequest, peerLinks } from "../../store/environments";
import { environmentOf, hasPermission } from "../../store/session";
import type { LinkRequestView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { errorStatus, StatusLine } from "../../ui/Status";
import { panel } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { accessLabels, LinkDialog, problems } from "../environments/LinkedMachines";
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
  const resolve = task(async (target: string | null) => {
    const thread = scope.threadId();
    const env = scope.envId();
    if (!pending() || !permitted() || !thread || !env) return;
    choosing.set(false);
    error.set(null);
    const result = await answerLinkRequest(env, thread, props.itemId, target);
    if (!result.ok) error.set(failureText(result.code));
  });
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
              <Button testID="link-request-decline" label={t("secret.decline")} disabled={resolve.busy()} onPress={() => void resolve(null)} />
              <Button testID="link-request-choose" variant="solid" label={t("peer.choose")} busy={choosing() && links.loading()}
                disabled={resolve.busy() || links.loading()} onPress={() => { error.set(null); choosing.set(true); }} />
            </View>
            <If when={choosing() && !links.loading() && links()?.supported && !links()?.error ? host() : undefined}>
              {(env) => <LinkDialog env={env()} links={links()?.links ?? []} initial={item().environmentId ?? undefined}
                request={item()} close={() => choosing.set(false)} linked={(_, target) => void resolve(target)} />}
            </If>
          </If>
        </View>
      )}
    </If>
  );
}
