// Whether a box is ticked; null for what is none.
function () {
  const box = this.nodeType === Node.ELEMENT_NODE ? this : this.parentElement;
  const field = box.matches("input[type=checkbox], input[type=radio]") ? box : box.control ?? box.querySelector("input[type=checkbox], input[type=radio]");
  if (field?.matches("input[type=checkbox], input[type=radio]")) return field.checked;
  const state = box.ariaChecked ?? box.ariaPressed;
  return state === null ? null : state === "true";
}
