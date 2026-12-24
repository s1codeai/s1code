import { signal } from "nsh";
import { watch } from "../../../lib/reactive";
import { onSshPrompts } from "../../../store/environments";
import type { SshPromptView } from "../../../store/types";
import { sshAvailable } from "../actions";

const prompts = signal<SshPromptView[]>([]);

export const addingPrompt = () => prompts().find((prompt) => prompt.adding);
export const backgroundPrompts = () => prompts().filter((prompt) => !prompt.adding);

export function followSshPrompts() {
  watch(sshAvailable, (available) => available ? onSshPrompts(prompts.set) : undefined);
}
