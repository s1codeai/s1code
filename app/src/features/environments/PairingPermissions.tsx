import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { groupBy } from "../../lib/collections";
import { togglePairingScope } from "../../store/environments";
import type { AccessLevel, PairingChoices, PairingScope } from "../../store/types";
import { Checkbox } from "../../ui/Checkbox";
import { SettingRows } from "../../ui/Setting";
import { settingCell } from "../../ui/styles";
import { Segmented } from "../../ui/Segmented";
import { Txt } from "../../ui/Txt";
import { accessNames } from "./Permissions";

const scopeNames: Record<PairingScope, () => string> = {
  read: () => t("sharing.scope.read"),
  operate: () => t("remote.runChats"),
  settings: () => t("remote.writeSettings"),
  providers: () => t("remote.manageProviders"),
  maintain: () => t("sharing.scope.maintain"),
  diagnostics: () => t("sharing.scope.diagnostics"),
  terminalRead: () => t("sharing.scope.terminalRead"),
  terminalOperate: () => t("remote.runTerminal"),
  filesRead: () => t("sharing.scope.filesRead"),
  filesWrite: () => t("sharing.scope.filesWrite"),
  sourceControl: () => t("remote.writeSource"),
  previewForward: () => t("browser.portForwarding"),
  accessRead: () => t("sharing.scope.accessRead"),
  accessWrite: () => t("remote.manageDevices"),
  relayRead: () => t("sharing.scope.relayRead"),
  relayWrite: () => t("sharing.scope.relayWrite"),
  relayConfigure: () => t("sharing.scope.relayConfigure"),
};

const groupNames = {
  project: () => t("sharing.scope.project"),
  tools: () => t("sharing.scope.tools"),
  host: () => t("sharing.scope.host"),
  grants: () => t("sharing.scope.grants"),
};

const groups: Record<PairingScope, keyof typeof groupNames> = {
  read: "project", operate: "project", filesRead: "project", filesWrite: "project", sourceControl: "project",
  terminalRead: "tools", terminalOperate: "tools", previewForward: "tools",
  settings: "host", providers: "host", maintain: "host", diagnostics: "host",
  accessRead: "grants", accessWrite: "grants", relayRead: "grants", relayWrite: "grants", relayConfigure: "grants",
};

const order = Object.keys(groups) as PairingScope[];

const byGroup = (scopes: PairingScope[]) => [...groupBy(scopes, (scope) => groups[scope])];

export function GrantedScopes(props: { scopes: PairingScope[]; testID: string }) {
  const sections = computed(() => byGroup(order.filter((scope) => props.scopes.includes(scope))));
  return (
    <View class="gap-1.5" testID={props.testID}>
      <Each of={sections()} key={(section) => section[0]}>
        {(section) => <View class="flex-row flex-wrap items-start gap-x-2">
          <View class="w-36"><Txt size="small" tone="3">{groupNames[section()[0]]()}</Txt></View>
          <View class="min-w-40 flex-1"><Txt size="small" tone="2">{section()[1].map((scope) => scopeNames[scope]()).join(" · ")}</Txt></View>
        </View>}
      </Each>
    </View>
  );
}

export function pairingPermissions(choices: PairingChoices, held?: { scopes: PairingScope[] }) {
  const preset = signal<AccessLevel>(held ? "custom" : "standard");
  const selected = signal(held ? choices.available.filter((scope) => held.scopes.includes(scope)) : choices.standard);
  const choose = (level: AccessLevel) => {
    preset.set(level);
    if (level === "standard") selected.set(choices.standard);
    if (level === "readOnly") selected.set(choices.readOnly);
  };
  const toggle = (scope: PairingScope, checked: boolean) =>
    selected.set(togglePairingScope(choices.available, selected(), scope, checked));
  const offered = order.filter((scope) => choices.available.includes(scope));
  const options = () => ({
    scopes: preset() === "custom" || choices.limited ? selected() : null,
    readOnly: preset() === "readOnly",
  });
  return { preset, selected, choose, toggle, offered, options, limited: choices.limited };
}

export function PermissionPicker(props: { name: string; grant: ReturnType<typeof pairingPermissions>; disabled: boolean }) {
  const { grant } = props;
  const sections = byGroup(grant.offered);
  const custom = () => grant.preset() === "custom";
  const selected = computed(() => new Set(grant.selected()));
  const hint = () => {
    if (grant.limited) return grant.selected().map((scope) => scopeNames[scope]()).join(" · ");
    return grant.preset() === "readOnly" ? t("sharing.access.readOnlyHint") : t("sharing.access.standardHint");
  };
  return (
    <View class="gap-2">
      <Txt size="small" tone="3">{t("sharing.allowOn", { name: props.name })}</Txt>
      <Segmented<AccessLevel> testID="sharing-access" label={t("sharing.access")} disabled={props.disabled}
        value={grant.preset()} onChange={grant.choose} options={[
          { value: "readOnly", label: accessNames.readOnly(), testID: "sharing-access-readOnly" },
          { value: "standard", label: grant.limited ? t("sharing.available") : accessNames.standard(), testID: "sharing-access-standard" },
          { value: "custom", label: accessNames.custom(), testID: "sharing-access-custom" },
        ]} />
      <If when={grant.limited}>
        <Txt size="small" tone="3" testID="sharing-access-limited">{t("sharing.limited")}</Txt>
      </If>
      <If when={custom()} else={
        <Txt size="small" tone="3">{hint()}</Txt>
      }>
        <SettingRows>
          <Each of={sections} key={(section) => section[0]}>
            {(section) => <View class={`${settingCell} gap-0.5 py-2`}>
              <Txt size="small" tone="3" weight="medium">{groupNames[section()[0]]()}</Txt>
              <Each of={section()[1]} key={(scope) => scope}>
                {(scope) => (
                  <Checkbox checked={selected().has(scope())} label={scopeNames[scope()]()} testID={`sharing-scope-${scope()}`}
                    disabled={props.disabled || scope() === "read"} onChange={(on) => grant.toggle(scope(), on)}>
                    <View class="min-w-0 flex-1 gap-0.5 py-1.5">
                      <Txt>{scopeNames[scope()]()}</Txt>
                      <If when={scope() === "read"}><Txt size="small" tone="3">{t("sharing.scope.required")}</Txt></If>
                      <If when={scope() === "terminalOperate" && selected().has(scope())}>
                        <Txt size="small" tone="warning" testID="sharing-command-warning">{t("sharing.scope.commandWarning")}</Txt>
                      </If>
                      <If when={scope() === "accessWrite" && selected().has(scope())}>
                        <Txt size="small" tone="warning">{t("sharing.scope.delegateWarning")}</Txt>
                      </If>
                      <If when={scope() === "relayConfigure" && selected().has(scope())}>
                        <Txt size="small" tone="warning">{t("sharing.scope.relayWarning")}</Txt>
                      </If>
                    </View>
                  </Checkbox>
                )}
              </Each>
            </View>}
          </Each>
        </SettingRows>
      </If>
    </View>
  );
}
