import { t } from "nsh/i18n";
import { joinDots } from "../../i18n/format";
import { threadTitle } from "../../shared/names";
import { currentThread } from "../../store/selection";
import { threadOf } from "../../store/session";
import type { FoundToolView, ItemView } from "../../store/types";
import { agentToolText, s1ToolName, s1ToolText } from "./s1tools";

const SUBJECTS = [
  "title", "name", "query", "question", "url", "uri", "file_path", "path", "pattern", "key", "repository",
  "number", "summary", "description", "text", "message", "command", "reason", "prompt", "id",
];
const CHATS = ["threadId", "targetThreadId"];
const SELECT = /^select:/i;

const spaced = (name: string) => name.replace(/([a-z0-9])([A-Z])/g, "$1 $2").replace(/[_\-./]+/g, " ").replace(/\s+/g, " ").trim();

export function readableTool(name: string): string {
  return spaced(name).replace(/\p{Lu}(?=\p{Ll})/gu, (letter) => letter.toLowerCase()) || name;
}

export function readableServer(name: string): string {
  return spaced(name).split(" ").filter((word, index, words) => word !== words[index - 1]).join(" ") || name;
}

export function foundToolLabel(tool: FoundToolView): string {
  const s1 = s1ToolName(tool.name, tool.server ?? undefined);
  if (s1) return joinDots([t("s1tool.server"), readableTool(s1.replace(/^s1_/, ""))]);
  return joinDots([...(tool.server ? [readableServer(tool.server)] : []), readableTool(tool.name)]);
}

function subjectOf(item: ItemView): string | undefined {
  const field = (name: string) => item.input.find((entry) => entry.name === name && !entry.json)?.text;
  for (const name of CHATS) {
    const id = field(name);
    const thread = id && threadOf(id, field("environmentId") ?? currentThread()?.envId);
    if (thread) return threadTitle(thread);
  }
  for (const name of SUBJECTS) {
    const text = field(name);
    if (text) return name === "number" ? t("step.numbered", { number: text }) : text;
  }
  return undefined;
}

export type ToolText = { verb?: string; who?: string; object?: string; none?: boolean };

function searchText(item: ItemView, live: boolean): ToolText {
  const query = item.input.find((entry) => entry.name === "query")?.text ?? (item.server || item.target === item.tool || s1ToolName(item.tool, item.target) ? "" : item.target);
  if (!SELECT.test(query)) {
    return { verb: live ? t("step.searchingTools") : t("step.searchedTools"), object: query || undefined, none: item.foundTools?.length === 0 };
  }
  const names = item.foundTools?.length ? item.foundTools.map(foundToolLabel) : query.replace(SELECT, "").split(",").map((name) => {
    const [, server, tool] = /^mcp__(.+?)__(.+)$/.exec(name.trim()) ?? [];
    return foundToolLabel({ server, name: tool ?? name.trim() });
  });
  return { verb: live ? t("step.loadingTools") : t("step.loadedTools"), object: names.join(", "), none: item.foundTools?.length === 0 };
}

export function toolText(item: ItemView, live: boolean): ToolText {
  if (item.toolSearch) return searchText(item, live);
  const server = item.server ?? undefined;
  const s1 = s1ToolName(item.tool, server ?? (item.target || undefined));
  if (s1) return { verb: s1ToolText(s1, live, item.browserShown), object: subjectOf(item) };
  const target = item.target && item.target !== item.tool && item.target !== server ? item.target : undefined;
  if (server) return { who: joinDots([readableServer(server), readableTool(item.tool)]), object: subjectOf(item) ?? target };
  const known = agentToolText(item.tool, live);
  const object = target ?? subjectOf(item);
  return known ? { verb: known, object } : { who: readableTool(item.tool), object };
}

export function showsInput(item: ItemView, object: string | undefined): boolean {
  return item.action === "call" && !item.toolSearch && item.input.some((entry) => entry.json || entry.text !== object);
}
