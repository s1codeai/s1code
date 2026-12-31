import { t } from "nsh/i18n";
import { tn } from "../i18n/format";
import { showNotice } from "../ui/TopNotice";
import type { IconName } from "../ui/icons";

export type CopiedThing =
  | "address" | "branch" | "command" | "contents" | "details" | "diagnostics" | "link" | "message" | "number" | "output" | "path" | "relativePath" | "title";

const copied: Record<CopiedThing, () => string> = {
  address: () => t("notice.copied.address"),
  branch: () => t("notice.copied.branch"),
  command: () => t("notice.copied.command"),
  contents: () => t("notice.copied.contents"),
  details: () => t("notice.copied.details"),
  diagnostics: () => t("notice.copied.diagnostics"),
  link: () => t("notice.copied.link"),
  message: () => t("notice.copied.message"),
  number: () => t("notice.copied.number"),
  output: () => t("notice.copied.output"),
  path: () => t("notice.copied.path"),
  relativePath: () => t("notice.copied.relativePath"),
  title: () => t("notice.copied.title"),
};

export function noticeCopied(what: CopiedThing) {
  showNotice({ kind: "copied", key: "copied", icon: "check", text: copied[what], parts: [{}] });
}

export function pairedNotice(name: string, view?: () => void) {
  showNotice({
    kind: "success", key: "computer", icon: "check", text: () => t("machines.bothConnected", { name }),
    action: view ? () => t("machines.showComputer") : undefined, parts: [{ act: view }],
  });
}

export function linkedNotice(source: string, target: string | undefined, both: boolean) {
  const text = () => {
    if (!target) return t("peer.linkedFrom", { source });
    return both ? t("peer.linkedBoth", { source, target }) : t("peer.linked", { name: source, target });
  };
  showNotice({ kind: "success", key: "agentLink", icon: "check", text, parts: [{}] });
}

export function noticeImported(count: number) {
  if (count > 0) showNotice({ kind: "success", key: "history", icon: "check", text: () => tn("welcome.importCount", count), parts: [{}] });
}

export function noticeFailed(text: () => string) {
  showNotice({ kind: "failed", key: "failed", icon: "alert-circle", text, parts: [{}] });
}

export type Undoable = {
  key: "done" | "draft" | "queue" | "unlink";
  icon: IconName;
  text: (count: number) => string;
  undo: () => void;
  gone?: () => void;
};

export function offerUndo({ key, icon, text, undo, gone }: Undoable) {
  showNotice({ kind: "undo", key, icon, text, action: () => t("notice.undo"), parts: [{ act: undo, gone }] });
}
