export default async (container, { token, setWidgetVisible }) => {
  const buttons = ["Pass", "Fail"].map((textContent) =>
    Object.assign(document.createElement("button"), { textContent }),
  );
  container.replaceChildren(...buttons);
  await setWidgetVisible(true);
  const passed = await new Promise((resolve) =>
    buttons.forEach((button, i) => (button.onclick = () => resolve(i === 0))),
  );
  container.replaceChildren();
  if (!passed) throw new Error("failed");
  return `${token} passed`;
};
