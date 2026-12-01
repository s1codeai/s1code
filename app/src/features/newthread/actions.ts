import { t } from "nsh/i18n";
import { addProject, type FailureCode } from "../../store/client";
import { failureText } from "../shell/failures";
import { reportAsync } from "../shell/feedback";

function folderFailure(code: FailureCode | null | undefined): string {
  return code === "invalidParams" ? t("failure.invalidFolder") : failureText(code);
}

export function pickProject() {
  reportAsync(
    addProject(t("new.pickFolder")).then((result) => result ?? { ok: true }),
    folderFailure,
  );
}
