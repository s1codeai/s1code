import { signal } from "nsh";
import { t } from "nsh/i18n";
import { persist } from "../../shared/feedback";
import type { ActionResult, BranchNamingMode } from "../../store/types";
import { TextField } from "../../ui/TextField";

export type BranchNamingPatch = { mode?: BranchNamingMode | null; prefix?: string | null; instructions?: string | null };

export function branchExample(mode: BranchNamingMode, prefix: string): string {
  if (mode === "custom") return t("settings.branchNamingCustomHint");
  const lead = prefix.trim();
  const plain = lead ? `${lead}/add-search` : "add-search";
  return t("settings.branchNaming.example", { branch: mode === "semantic" ? "feat/add-search" : plain });
}

export function branchNamingFields(props: {
  mode: () => BranchNamingMode;
  prefix: () => string;
  instructions: () => string;
  disabled: () => boolean;
  save: (patch: BranchNamingPatch) => Promise<ActionResult>;
}) {
  const typed = signal<string | null>(null);
  return {
    example: () => branchExample(props.mode(), typed() ?? props.prefix()),
    body: () => {
      if (props.mode() === "semantic") return undefined;
      if (props.mode() === "custom") return (
        <TextField testID="setting-branch-name-instructions" multiline width="full" label={t("settings.branchNamingInstructions")}
          placeholder={t("settings.branchNamingInstructionsPlaceholder")} value={props.instructions()} disabled={props.disabled()}
          onCommit={(value) => persist(props.save({ instructions: value }))} />
      );
      return (
        <TextField testID="setting-branch-name-prefix" width="full" mono label={t("settings.branchNamingPrefix")}
          placeholder={t("settings.branchNamingNoPrefix")} value={props.prefix()} disabled={props.disabled()}
          onDraft={typed.set}
          onCommit={(value) => persist(props.save({ prefix: value }))} />
      );
    },
  };
}
