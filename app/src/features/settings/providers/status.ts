import { t } from "nsh/i18n";
import { agentSettings } from "../../../store/settings";
import type { AgentKind, AgentStatus, AgentView } from "../../../store/types";
import { busyStatus, errorStatus, warningStatus, type Status } from "../../../ui/Status";

export function providerChecking(agent: AgentView): boolean {
  return agent.enabled && (agent.status === "checking" || agent.probePending);
}

const keyVendors: Partial<Record<AgentKind, string>> = { codex: "OpenAI", grok: "xAI" };

export function providerPlan(agent: AgentView, compact = false): string {
  const health = agent.health;
  const type = health?.authType;
  if (type === "opencodeGo" || type === "opencodeConsole") {
    const product = type === "opencodeGo" ? t("usage.openCode.go") : t("usage.openCode.console");
    return compact ? product : [product, health?.authLabel].filter(Boolean).join(" · ");
  }
  if (type === "customEndpoint") return t("settings.provider.customEndpoint");
  if (type === "oauth-personal" && agent.kind === "agy") return t("settings.provider.googleAccount");
  if (type === "agent-platform") return t("settings.provider.googlePlatform");
  if (type === "gemini-api-key") return t("settings.provider.apiBilling", { provider: "Gemini" });
  if (type === "apiKey") return t("settings.provider.apiBilling", { provider: keyVendors[agent.kind] ?? "Anthropic" });
  if (type === "claudeAi") return t("settings.provider.claudeAccount");
  const label = health?.authLabel;
  const suffix = " Subscription";
  if (label?.endsWith(suffix)) {
    const plan = label.slice(0, -suffix.length);
    return compact ? plan : t("settings.provider.subscription", { plan });
  }
  if (label) return label;
  if (agent.limits?.plan && agent.kind !== "fake") return t("usage.planName", { plan: agent.limits.plan });
  return "";
}

export function accountIdentity(agent: AgentView): string {
  return [providerPlan(agent), agent.health?.email].filter(Boolean).join(" · ");
}

const worksWithoutAccount = (agent: AgentView) => (agent.kind === "pi" || agent.kind === "opencode") && !agent.health?.authLabel;

export const knownAccount = (agent: AgentView) =>
  worksWithoutAccount(agent) ? t("settings.provider.available") : t("settings.provider.authenticated");

export function providerSummary(agent: AgentView, detail: boolean): string {
  const health = agent.health;
  if (providerChecking(agent)) return t("settings.provider.checkingInstall");
  if (!health) return statusText(agent);
  if (health.state === "disabled") return t("settings.provider.disabled");
  if (health.message === "shadowHomeInvalid") return t("settings.provider.shadowHomeInvalid");
  if (!health.installed) return t("settings.provider.notFound");
  if (health.message === "versionUnsupported") return t("settings.provider.versionUnsupported");
  const label = providerPlan(agent);
  if (health.authStatus === "unauthenticated") {
    return label ? t("settings.provider.unauthenticatedWith", { label }) : t("settings.provider.unauthenticated");
  }
  if (health.message === "signInUnchecked") return t("settings.provider.signInUnchecked");
  if (health.state === "warning") return t("settings.provider.warning");
  if (health.state === "error") return t("settings.provider.unavailable");
  if (health.authStatus === "authenticated") {
    if (worksWithoutAccount(agent)) {
      const account = knownAccount(agent);
      return label ? t("settings.provider.statusWithLabel", { account, label }) : account;
    }
    if (!detail && accountIdentity(agent)) return accountIdentity(agent);
    if (["apiKey", "gemini-api-key", "customEndpoint"].includes(health.authType)) return label;
    const account = detail && health.email ? t("settings.provider.authenticatedAs", { email: health.email }) : t("settings.provider.authenticated");
    return label ? t("settings.provider.statusWithLabel", { account, label }) : account;
  }
  if (health.authType === "customEndpoint") return label;
  return t("settings.provider.available");
}

export function checkedLabel(checked: number, now: number): string {
  const minutes = Math.floor((now - checked) / 60_000);
  return minutes < 1 ? t("settings.provider.checkedNow") : t("settings.provider.checkedMinutes", { n: minutes });
}

export function providerVersion(version: string): string {
  const agy = /^agy_acp_server_(\d{4})(\d{2})(\d{2})_\d+(?:_(\w+))?$/.exec(version);
  if (agy) return `${agy[1]}-${agy[2]}-${agy[3]}${agy[4] ? ` ${agy[4]}` : ""}`;
  return /^\d/.test(version) ? `v${version}` : version;
}

const statusTexts: Record<AgentStatus, () => string> = {
  ready: () => t("settings.status.ready"),
  unauthenticated: () => t("settings.status.signedOut"),
  notInstalled: () => t("settings.status.missing"),
  disabled: () => t("settings.status.disabled"),
  checking: () => t("settings.status.checking"),
};

function statusText(agent: AgentView): string {
  return statusTexts[agent.status]();
}

export const missing = (agent: AgentView) => agent.enabled && !providerChecking(agent)
  && (agent.health ? !agent.health.installed : agent.status === "notInstalled");

export const notInstalled = (agent: AgentView, envId: string) => missing(agent) && agent.kind !== "acp"
  && !agentSettings(agent.agentId, envId).binaryPath.trim();

export const signedOut = (agent: AgentView) => agent.enabled && !!agent.health?.installed && agent.health.authStatus === "unauthenticated";

export function accountProblem(agent: AgentView, envId: string): Status | null {
  const health = agent.health;
  if (!agent.enabled || notInstalled(agent, envId)) return null;
  if (providerChecking(agent)) return busyStatus(t("settings.provider.checkingInstall"));
  if (missing(agent) || signedOut(agent)) return warningStatus(providerSummary(agent, false));
  if (health?.message === "signInUnchecked") return null;
  if (health?.state === "error") return errorStatus(providerSummary(agent, false));
  return health?.state === "warning" ? warningStatus(providerSummary(agent, false)) : null;
}

export const accountTitle = (agent: AgentView) => providerPlan(agent) || t("settings.provider.account");
