// What a field contains after it was filled in. If nothing has arrived, the value is set directly; fields for numbers take nothing while the page is not drawn.
function (text) {
  const element = this.nodeType === Node.ELEMENT_NODE ? this : this.parentElement;
  const field = element.matches("input, textarea") || element.isContentEditable ? element : element.control ?? element.querySelector("input, textarea, [contenteditable]");
  const value = () => field.isContentEditable ? field.innerText.trim() : field.value;
  if ((!value() || field.type === "number" && value() !== text) && text && !field.isContentEditable) {
    field.value = text;
    field.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
  }
  return { value: value(), secret: field.type === "password" };
}
