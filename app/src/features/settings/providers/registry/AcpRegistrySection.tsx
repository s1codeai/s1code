import { openUrl, resource, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { acpRegistrySearch, acpRegistryPrepare, providerUsesRegistryAgent } from "../../../../store/settings";
import { hasPermission } from "../../../../store/session";
import { control } from "../../../../ui/control";
import { settingCell, softCard } from "../../../../ui/styles";
import { settingsTarget as env } from "../../../environments/target";
import type { RegistryAgentView, RegistryCatalogView, RegistryFailure } from "../../../../store/types";
import { Button } from "../../../../ui/Button";
import { RowEnd, SettingRows } from "../../../../ui/Setting";
import { IconButton } from "../../../../ui/IconButton";
import { SearchField } from "../../../../ui/TextField";
import { errorStatus, StatusLine } from "../../../../ui/Status";
import { pressedSlot } from "../../../../ui/failure";
import { report } from "../../../../shared/feedback";
import { Txt } from "../../../../ui/Txt";

const featured = ["cline", "github-copilot-cli", "qwen-code"];

function failureLabel(error: RegistryFailure): string {
  switch (error) {
    case "disconnected": return t("settings.registry.disconnected");
    case "registryUnavailable": return t("settings.registry.unavailable");
    case "catalogChanged": return t("settings.registry.changed");
    case "confirmationRequired": return t("settings.registry.confirmationRequired");
    case "runnerUnavailable": return t("settings.registry.runnerUnavailable");
    case "downloadFailed": return t("settings.registry.downloadFailed");
    case "checksumMismatch": return t("settings.registry.checksumMismatch");
    case "archiveInvalid": return t("settings.registry.archiveInvalid");
    case "installFailed": return t("settings.registry.installFailed");
  }
}

export function AcpRegistrySection(props: {
  active: boolean;
  onPreparing: (preparing: boolean) => void;
  onRegistry: (agent: RegistryAgentView) => void;
  onCustom: () => void;
}) {
  const query = signal("");
  const expanded = signal(false);
  const confirmation = signal<RegistryAgentView | null>(null);
  const preparing = signal<string | null>(null);
  const failure = signal<RegistryFailure | null>(null);
  const search = resource(() => props.active && hasPermission(env(), "providersManage") && { text: query() }, ({ text }) => acpRegistrySearch(text, env()));
  const catalog = (): RegistryCatalogView | null => search() ?? null;

  const results = () => catalog()?.agents ?? [];
  const visible = () => {
    if (expanded() || query().trim()) return results();
    const top = featured.flatMap((id) => results().filter((agent) => agent.agentId === id));
    return [...top, ...results().filter((agent) => !featured.includes(agent.agentId))].slice(0, 3);
  };
  const remaining = () => results()
    .filter((agent) => !visible().includes(agent))
    .slice(0, 5)
    .map((agent) => agent.name)
    .join(", ");
  const reload = () => search.refetch();
  const failureStatus = () => {
    const error = failure();
    return errorStatus(error ? failureLabel(error) : null);
  };
  const prepare = async (agent: RegistryAgentView, install: boolean) => {
    if (preparing()) return;
    const slot = pressedSlot();
    failure.set(null);
    preparing.set(agent.agentId);
    props.onPreparing(true);
    try {
      const error = await acpRegistryPrepare(agent, install, env());
      if (error) {
        if (error === "confirmationRequired") confirmation.set(agent);
        if (error === "catalogChanged") {
          confirmation.set(null);
          reload();
        }
        if (confirmation()) failure.set(error);
        else report({ ok: false }, () => failureLabel(error), slot);
        return;
      }
      confirmation.set(null);
      props.onRegistry(agent);
    } finally {
      preparing.set(null);
      props.onPreparing(false);
    }
  };

  return (
    <If when={props.active}>
      <View class="gap-2" testID="provider-registry">
        <Txt size="small" tone="3">{t("settings.registry.heading")}</Txt>
        <View class={`overflow-hidden ${softCard}`}>
          <View class="min-w-0 flex-row items-center gap-1 px-3 pb-1.5 pt-2.5">
            <SearchField
              value={query()} testID="provider-registry-search"
              placeholder={catalog()?.total ? t("settings.registry.searchCount", { count: catalog()?.total ?? 0 }) : t("settings.registry.search")}
              onChange={(value) => {
                query.set(value.slice(0, 160));
                failure.set(null);
                if (!preparing()) confirmation.set(null);
              }}
            />
            <RowEnd><Button icon="terminal" label={t("settings.registry.custom")} disabled={!!preparing()}
              testID="provider-registry-custom" onPress={props.onCustom} /></RowEnd>
          </View>
          <SettingRows>
            <If when={hasPermission(env(), "providersManage") && catalog() === null}>
              <RegistryLine><Txt tone="3" size="small" pulse>{t("settings.registry.loading")}</Txt></RegistryLine>
            </If>
            <If when={hasPermission(env(), "providersManage") ? catalog()?.error : undefined}>{(error) => (
              <RegistryLine>
                <View class="min-w-0 flex-1"><StatusLine status={errorStatus(failureLabel(error()))} /></View>
                <RowEnd><Button label={t("settings.registry.retry")} onPress={reload} /></RowEnd>
              </RegistryLine>
            )}</If>
            <If when={hasPermission(env(), "providersManage") && !catalog()?.error && catalog() && !results().length}>
              <RegistryLine><Txt tone="3" size="small">{t("settings.registry.empty")}</Txt></RegistryLine>
            </If>
            <If when={confirmation()} else={
              <>
                <Each of={visible()} key={(agent) => agent.agentId}>{(agent) => (
                  <RegistryRow agent={agent()} preparing={preparing()} online={hasPermission(env(), "providersManage")} choose={() => {
                    if (agent().availability === "installed") void prepare(agent(), false);
                    else { failure.set(null); confirmation.set(agent()); }
                  }} />
                )}</Each>
                <If when={!query().trim() && results().length > 3}>
                  <RegistryLine>
                    <Txt grow size="small" tone="3" lines={1}>{expanded() ? "" : remaining()}</Txt>
                    <RowEnd><Button label={expanded() ? t("sidebar.less") : t("settings.registry.showAll")} labels={[t("sidebar.less"), t("settings.registry.showAll")]}
                      testID="provider-registry-show-all" onPress={() => expanded.set(!expanded())} /></RowEnd>
                  </RegistryLine>
                </If>
              </>
            }>{(agent) => (
              <View class={`gap-1 py-2.5 ${settingCell}`} testID="provider-registry-confirmation">
                <Txt weight="medium">{t("settings.registry.confirmTitle", { name: agent().name })}</Txt>
                <StatusLine status={failureStatus()} hint={t("settings.registry.confirmDescription", { version: agent().version })} />
                <View class="mt-1 flex-row items-center justify-end gap-1">
                  <Button label={t("common.cancel")} disabled={!!preparing()}
                    testID="provider-registry-cancel-install" onPress={() => { confirmation.set(null); failure.set(null); }} />
                  <Button label={preparing() ? t("settings.registry.installing") : t("settings.provider.install")} labels={[t("settings.registry.installing"), t("settings.provider.install")]}
                    busy={!!preparing()} disabled={!!preparing() || !hasPermission(env(), "providersManage")} variant="solid"
                    testID="provider-registry-install" onPress={() => void prepare(agent(), true)} />
                </View>
              </View>
            )}</If>
          </SettingRows>
        </View>
      </View>
    </If>
  );
}

function RegistryLine(props: { children: JSX.Element }) {
  return <View class={`min-h-10 min-w-0 flex-row items-center gap-1 py-1.5 ${settingCell}`}>{props.children}</View>;
}

function RegistryRow(props: { agent: RegistryAgentView; preparing: string | null; online: boolean; choose: () => void }) {
  const agent = () => props.agent;
  const added = () => providerUsesRegistryAgent(agent().agentId, env());
  const installed = () => agent().availability === "installed";
  const needsRunner = () => agent().availability === "runnerUnavailable";
  const pending = () => props.preparing === agent().agentId;
  const actionLabel = () => {
    if (added()) return t("settings.registry.added");
    return installed() ? t("settings.model.add") : t("settings.registry.installPrompt");
  };
  return (
    <View class={`min-h-12 min-w-0 flex-row items-center gap-2.5 py-2 ${settingCell}`}>
      <View class={`shrink-0 items-center justify-center bg-surface-2 ${control[28].square} ${control[28].corner}`}>
        <Txt size="kbd" weight="medium" tone="3">{Array.from(agent().name).slice(0, 2).join("")}</Txt>
      </View>
      <View class="min-w-0 flex-1">
        <Txt lines={1} weight="medium">{agent().name}</Txt>
        <Txt lines={1} size="small" tone="3">{needsRunner()
          ? t("settings.registry.requiresRunner", { runner: agent().distribution === "npx" ? "npm" : "uv" })
          : agent().description}</Txt>
      </View>
      <If when={agent().aboutUrl}>{(url) => (
        <IconButton icon="external" label={t("settings.registry.about", { name: agent().name })}
          onPress={() => void openUrl(url())} />
      )}</If>
      <Button
        label={actionLabel()} labels={[t("settings.registry.added"), t("settings.model.add"), t("settings.registry.installPrompt")]}
        variant="outline" busy={pending()} disabled={added() || needsRunner() || props.preparing !== null || !props.online}
        testID={`provider-registry-agent-${agent().agentId}`} onPress={props.choose}
      />
    </View>
  );
}
