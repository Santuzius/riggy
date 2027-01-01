// Brings an element into view and says where to click it, or what is in the way. The place is that of its first line in its own document.
function (isForPointer) {
  const shown = element => element.checkVisibility({ visibilityProperty: true }) && [...element.getClientRects()].some(box => box.width > 1 && box.height > 1);
  let element = this.nodeType === Node.ELEMENT_NODE ? this : this.parentElement;
  if (!element?.isConnected) return { state: "gone" };
  // Nice checkboxes are often a label with an invisible one in it.
  if (!shown(element)) element = [...element.labels ?? []].find(shown) ?? element;
  if (!shown(element)) return { state: "hidden" };
  if (this.matches?.(":disabled") || element.closest("[aria-disabled=true]")) return { state: "disabled" };
  const first = () => [...element.getClientRects()].find(box => box.width > 1 && box.height > 1);
  const inView = box => box.top >= 0 && box.left >= 0 && box.bottom <= innerHeight && box.right <= innerWidth;
  if (!inView(first())) element.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
  const box = first(), x = box.x + box.width / 2, y = box.y + box.height / 2;
  const place = { state: "ready", x, y, left: box.x, top: box.y, width: box.width, height: box.height };
  if (!isForPointer) return place;
  let hit = document.elementFromPoint(x, y);
  while (hit?.shadowRoot) {
    const inner = hit.shadowRoot.elementFromPoint(x, y);
    if (!inner || inner === hit) break;
    hit = inner;
  }
  if (!hit) return { state: "outside" };
  for (let part = hit; part; part = part.parentNode ?? part.host) if (part === element) return place;
  const label = hit.closest("label");
  if (label && (label.control === this || label.contains(element)) || hit.contains(element)) return place;
  const window = hit.closest("dialog, [role=dialog], [role=alertdialog], [aria-modal=true]") ?? hit;
  const text = (window.ariaLabel || window.innerText || window.id || window.className || "").toString().trim().replace(/\s+/g, " ").slice(0, 100);
  return { state: "covered", by: `${window.tagName.toLowerCase()} "${text}"` };
}
