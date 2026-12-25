import type { JSX } from "nsh";
import { isNarrow } from "../../../ui/layout";
import type { AddWay } from "../actions";

export type Added = { envId: string; name: string; known: boolean; way: AddWay; note?: string };

export type WayContext = {
  expected: () => string | undefined;
  active: () => boolean;
  ready: (found: { envId: string; name?: string | null; note?: string }) => void;
};

export type WayView = {
  body: () => JSX.Element;
  actions: () => JSX.Element;
  back: () => { label: string; run: () => void } | undefined;
  dismiss?: () => string | undefined;
  holds: () => boolean;
  submit: () => void;
};

export const formHeight = () => isNarrow() ? 200 : 188;
