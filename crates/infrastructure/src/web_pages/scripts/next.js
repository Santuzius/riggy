// Goes to page `number` of a list: returns the address of the control for it, or true if it had to be pressed; none if there is none. Arrows often have no text, so labels come first, then "Next", then the number itself.
(number, pattern) => {
  const isShown = (element) => element.checkVisibility({ visibilityProperty: true }) && element.getBoundingClientRect().width > 1 && !element.disabled && element.getAttribute('aria-disabled') !== 'true';
  const labelled = `[data-page='${number}'], [data-page-number='${number}'], [aria-label='Seite ${number}' i], [aria-label='Page ${number}' i], a[rel=next], [aria-label*=next i], [aria-label*=weiter i], [aria-label*=nächste i], [title*=nächste i], [title*='next page' i], .next > a, a.next, li.next a, .pagination-next a, a.pagination-next`;
  const byText = (pattern) => {
    const fits = new RegExp(pattern, 'i');
    for (const controls of ['a, button, [role=button], [role=link], input[type=button], input[type=submit]', 'li, span']) {
      for (const element of document.querySelectorAll(controls)) {
        const text = (element.innerText || element.value || element.getAttribute('aria-label') || '').trim();
        if (fits.test(text) && isShown(element)) return element;
      }
    }
    return null;
  };
  const control = [...document.querySelectorAll(labelled)].find(isShown) || byText(pattern) || byText(`^\\s*${number}\\s*$`);
  if (!control) return null;
  const target = control.tagName === 'A' ? control.getAttribute('href') : null;
  if (target && !target.startsWith('#') && !target.startsWith('javascript:')) return control.href;
  control.scrollIntoView({ block: 'center' });
  control.click();
  return true;
}
