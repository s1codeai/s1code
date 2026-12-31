import type { AgentKind } from "../../../store/types";

export const API_KEY = "apiKey";

const accepts: Record<AgentKind, boolean> = {
  claude: true, codex: true, grok: true, agy: false, pi: false, opencode: false, dsh: false, acp: false, fake: false,
};

export const takesApiKey = (kind: AgentKind) => accepts[kind];
