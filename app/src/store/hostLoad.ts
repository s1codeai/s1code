import { Client } from "s1-native";
import { computed, signal } from "nsh";
import { latest, watch } from "../lib/reactive";
import { visibleTimer } from "../lib/windowFocus";
import { isOnline, isResuming } from "./session";
import type { HostLoadView } from "./types";

const REFRESH_MS = 5_000;
const recent = new Map<string, HostLoadView | null>();

export function hostLoad(envId: () => string): () => HostLoadView | null | undefined {
  const load = signal<HostLoadView | null | undefined>(undefined);
  const timer = visibleTimer();
  const turn = latest();
  let owner: string | undefined;
  watch(computed(() => JSON.stringify([envId(), isOnline(envId()), isResuming(envId())])), () => {
    const env = envId();
    const current = turn();
    const known = owner === env && load() !== null;
    owner = env;
    timer.cancel();
    if (!isOnline(env)) {
      if (!known || !isResuming(env)) load.set(null);
      return;
    }
    if (!known) load.set(recent.get(env));
    const read = () => void Client.hostLoad(env).then((view) => {
      if (!current()) return;
      recent.set(env, view ?? null);
      load.set(view ?? null);
      timer.after(REFRESH_MS, read);
    });
    read();
  });
  return () => load();
}
