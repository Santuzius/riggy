// Notes whether the next press reaches the document.
() => {
  globalThis.riggyPressed = false;
  for (const kind of ["pointerdown", "mousedown"]) addEventListener(kind, () => { globalThis.riggyPressed = true; }, { capture: true, once: true });
}
