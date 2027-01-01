// Opens what is folded, makes addresses whole, marks what nobody can see, and brings the insides of web components into the page, where the libraries look for text. Returns how many there were.
() => {
  for (const folded of document.querySelectorAll('details:not([open])')) folded.open = true;
  // Whole addresses, since the text leaves the page.
  for (const link of document.querySelectorAll('a[href]')) if (!link.getAttribute('href').startsWith('#') && /^https?:$/.test(link.protocol)) link.setAttribute('href', link.href);
  const each = (root, work) => {
    for (const element of root.querySelectorAll('*')) {
      work(element);
      if (element.shadowRoot) each(element.shadowRoot, work);
    }
  };
  // While a question is open, such as one about cookies, websites mark everything behind it like this. The user still sees it.
  const isAsking = [...document.querySelectorAll('[aria-modal=true], dialog[open], [role=dialog], [role=alertdialog]')].some((dialog) => dialog.checkVisibility({ visibilityProperty: true }) && dialog.getClientRects().length > 0);
  const isBehind = (element) => isAsking && (element.innerText || '').length > 200 && !element.closest('[aria-modal=true], dialog, [role=dialog], [role=alertdialog]');
  each(document, (element) => {
    const style = getComputedStyle(element);
    if (style.display === 'none' || style.visibility === 'hidden' || (element.getAttribute('aria-hidden') === 'true' && !isBehind(element))) element.setAttribute('data-riggy-hidden', '');
  });
  let components = 0;
  // Innermost first, as ordinary children of their host.
  const flatten = (root) => {
    for (const element of root.querySelectorAll('*')) {
      if (!element.shadowRoot) continue;
      flatten(element.shadowRoot);
      const inside = document.createElement('div');
      inside.setAttribute('data-riggy-component', element.tagName.toLowerCase());
      inside.innerHTML = element.shadowRoot.innerHTML;
      element.appendChild(inside);
      components++;
    }
  };
  flatten(document);
  return components;
}
