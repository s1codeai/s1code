import { signal } from "nsh";

const revision = signal(0);

export const accessRevision = () => revision();
export const refreshAccess = () => revision.update((value) => value + 1);
