// Presses the first visible control whose whole text fits the pattern and returns that text; none if there is none. Real controls come first, since a click on the list entry around a link does nothing.
(pattern) => {
  const fits = new RegExp(pattern, 'i');
  const CONTROLS = ['a, button, [role=button], [role=link], input[type=button], input[type=submit]', 'li, span'];
  const roots = [document];
  for (let at = 0; at < roots.length; at++) for (const element of roots[at].querySelectorAll('*')) if (element.shadowRoot) roots.push(element.shadowRoot);
  for (const controls of CONTROLS) for (const root of roots) for (const element of root.querySelectorAll(controls)) {
    const text = (element.innerText || element.value || element.getAttribute('aria-label') || '').trim();
    if (text.length > 80 || !fits.test(text) || element.disabled || !element.checkVisibility({ visibilityProperty: true })) continue;
    const box = element.getBoundingClientRect();
    if (box.width < 2 || box.height < 2) continue;
    element.scrollIntoView({ block: 'center' });
    element.click();
    return text;
  }
  return null;
}
