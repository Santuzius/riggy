// The elements that a selector or an attribute fits, also within web components, and the value of that attribute.
(selector, attribute) => {
  const found = [];
  const look = root => {
    found.push(...root.querySelectorAll(selector));
    for (const element of root.querySelectorAll("*")) if (element.shadowRoot) look(element.shadowRoot);
  };
  look(document);
  const shown = element => element.checkVisibility({ visibilityProperty: true });
  return [found.slice(0, 50), found.slice(0, 50).map(element => [attribute ? element.getAttribute(attribute) : "", shown(element), found.length])];
}
