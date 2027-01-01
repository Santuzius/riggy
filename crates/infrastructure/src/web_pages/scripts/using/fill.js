// Enters a text in place of what is in a field, in the way of an editor: the page hears of it as if it had been typed, also in a tab that is not in front, which hears of no keys. Fields without a cursor get their value at once.
function (text) {
  const element = this.nodeType === Node.ELEMENT_NODE ? this : this.parentElement;
  const field = element.matches("input, textarea, [contenteditable]") || element.isContentEditable ? element : element.control ?? element.querySelector("input, textarea, [contenteditable]");
  if (!field) return { kind: "none", tag: element.tagName.toLowerCase() };
  if (field.readOnly) return { kind: "readonly" };
  const type = field.tagName === "INPUT" ? field.type : "";
  if (["checkbox", "radio", "file", "button", "submit", "reset", "image"].includes(type)) return { kind: "none", tag: type };
  field.focus();
  if (["date", "time", "month", "week", "datetime-local", "color", "range"].includes(type)) {
    field.value = text;
    field.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
    field.dispatchEvent(new Event("change", { bubbles: true }));
    return { kind: "set", value: field.value, type };
  }
  if (field.isContentEditable) getSelection().selectAllChildren(field);
  else field.select();
  if (text) document.execCommand("insertText", false, text);
  else document.execCommand("delete");
  return { kind: "text" };
}
