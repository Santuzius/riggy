// Chooses an entry of a list by its text or its value.
function (wanted) {
  const list = this.matches?.("select") ? this : this.control ?? this.querySelector?.("select");
  if (!list || list.tagName !== "SELECT") return { kind: "none" };
  if (list.disabled) return { kind: "disabled" };
  const even = text => text.trim().replace(/\s+/g, " ").toLowerCase();
  const entries = [...list.options];
  const entry = entries.find(entry => entry.label.trim() === wanted || entry.value === wanted)
    ?? entries.find(entry => even(entry.label) === even(wanted)) ?? entries.find(entry => even(entry.label).includes(even(wanted)));
  if (!entry) return { kind: "missing", entries: entries.slice(0, 40).map(entry => entry.label.trim()), all: entries.length };
  list.focus();
  if (list.multiple) entry.selected = true;
  else list.value = entry.value, list.selectedIndex = entry.index;
  list.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
  list.dispatchEvent(new Event("change", { bubbles: true }));
  return { kind: "chosen", label: entry.label.trim() };
}
