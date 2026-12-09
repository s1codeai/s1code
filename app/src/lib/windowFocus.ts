import { signal } from "nsh";

const focused = signal(true);

export const windowFocused = () => focused();
export const setWindowFocused = (value: boolean) => focused.set(value);
