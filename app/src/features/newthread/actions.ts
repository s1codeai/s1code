import { t } from "nsh/i18n";
import { addProject } from "../../store/client";
import { reportAsync } from "../composer/Composer";

export function pickProject() {
  reportAsync(addProject(t("new.pickFolder")).then((result) => result ?? { ok: true }));
}
