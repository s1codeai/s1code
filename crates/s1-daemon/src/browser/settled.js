new Promise((done) => {
  const drawn = () => setTimeout(() => done(true), 300);
  setTimeout(() => done(false), 5000);
  const loaded = () => document.fonts.ready.then(drawn, drawn);
  if (document.readyState === "complete") loaded();
  else addEventListener("load", loaded, { once: true });
})
