// What can be clicked although nothing in the HTML says so, and fields that are none of HTML's: the elements and their texts.
() => {
  const usual = "a[href], button, input, select, textarea, summary, option, label, [role=button], [role=link], [role=checkbox], [role=radio], [role=switch], [role=tab], [role=menuitem], [role=menuitemcheckbox], [role=menuitemradio], [role=option], [role=treeitem], [role=combobox], [role=textbox], [role=searchbox], [role=slider], [role=spinbutton]";
  const elements = [], texts = [];
  const isOwn = element => {
    if (element.isContentEditable) return !element.parentElement?.isContentEditable && !element.matches(usual);
    if (element.matches(usual) || element.closest(usual)) return false;
    const points = e => getComputedStyle(e).cursor === "pointer";
    return (element.onclick || element.hasAttribute("onclick") || points(element) && !(element.parentElement && points(element.parentElement)))
      // What only holds other things to click is none itself.
      && element !== document.body && element !== document.documentElement && !element.querySelector(usual);
  };
  const look = root => {
    for (const element of root.querySelectorAll("*")) {
      if (element.shadowRoot) look(element.shadowRoot);
      if (elements.length >= 60) return;
      if (!isOwn(element) || !element.checkVisibility({ visibilityProperty: true })) continue;
      const box = element.getBoundingClientRect();
      if (box.width < 3 || box.height < 3) continue;
      elements.push(element);
      texts.push([element.isContentEditable ? "field" : "clickable", element.ariaLabel || element.isContentEditable && element.getAttribute("placeholder") || (element.isContentEditable ? "" : element.innerText?.trim()) || element.title || element.querySelector("img[alt]")?.alt || element.id || "", element.isContentEditable ? element.innerText.trim() : null]);
    }
  };
  look(document);
  return [elements, texts];
}
