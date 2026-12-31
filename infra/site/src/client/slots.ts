import { find } from "./clerk.ts";

export const slots = (
  place: HTMLElement,
  clean: (text: string) => string,
  changed: (text: string) => void,
) => {
  const input = find<HTMLInputElement>("input", place);
  const boxes = [...place.querySelectorAll("i")];
  const draw = () => {
    boxes.forEach((box, i) => {
      box.textContent = input.value[i] ?? "";
      box.className = i === input.value.length ? "at" : "";
    });
    place.classList.remove("bad");
  };
  input.addEventListener("input", () => {
    input.value = clean(input.value).slice(0, boxes.length);
    draw();
    changed(input.value);
  });
  return {
    focus: () => input.focus(),
    lock: (locked: boolean) => (input.disabled = locked),
    clear: () => {
      input.value = "";
      draw();
    },
    refuse: () => {
      place.classList.add("bad");
      input.focus();
      input.select();
    },
  };
};
