// Notes whether a key reaches the document. It is one that does nothing, and the page hears nothing of it.
() => {
  globalThis.riggyHeard = false;
  const hear = event => {
    if (event.key !== "Shift") return;
    globalThis.riggyHeard = true;
    event.stopImmediatePropagation();
    if (event.type === "keyup") for (const kind of ["keydown", "keyup"]) removeEventListener(kind, hear, { capture: true });
  };
  for (const kind of ["keydown", "keyup"]) addEventListener(kind, hear, { capture: true });
}
