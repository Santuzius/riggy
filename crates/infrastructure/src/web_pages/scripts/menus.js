// The menus of a page, collected where it is shown, since only there can be told what is visible.
// - top: the bar at the top, the outermost header outside of the content that starts within the first 400 pixels, else the first menu there. Some news sites call the head of every article a header, so the place decides, not the name alone.
// - others: every other outermost menu, such as tabs, breadcrumbs and page numbers. Each is marked with its number, so that it can be put back where it stood.
// Entries are the visible links, buttons and settings in the order of the page, without repeats. Left out are entries of closed menus, and buttons whose only text is for screen readers, since they only work the menu. A link that only a label names, such as a logo, stays.
() => {
  const outside = 'main, article, footer, aside, [role=main], [role=contentinfo], [role=complementary]';
  const atTop = (e) => { const r = e.getBoundingClientRect(); return r.height > 0 && r.top + scrollY < 400; };
  let roots = [...document.querySelectorAll('header, [role=banner]')].filter(e => !(e.parentElement && e.parentElement.closest('header, [role=banner], ' + outside)) && !e.closest('[data-riggy-hidden]') && atTop(e));
  if (!roots.length) roots = [...document.querySelectorAll('nav, [role=navigation]')].filter(e => !e.closest(outside + ', [data-riggy-hidden]') && atTop(e)).slice(0, 1);
  // Text a sighted reader sees: screen-reader-only spans (clipped or 1 px boxes) are skipped.
  const shown = (e) => { const r = e.getBoundingClientRect(), s = getComputedStyle(e); return r.width > 2 && r.height > 2 && s.clip === 'auto' && (s.clipPath === 'none' || !s.clipPath); };
  const visibleText = (el) => {
    const w = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    let t = '';
    for (let n = w.nextNode(); n; n = w.nextNode()) if (n.parentElement && shown(n.parentElement)) t += ' ' + n.textContent;
    return t;
  };
  const items = (containers) => {
    const out = [], seen = new Set();
    for (const root of containers) for (const el of root.querySelectorAll('a[href], button, [role=button], [role=menuitem], [role=tab], input[type=radio], input[type=checkbox], select')) {
      // Settings in a menu (Wikipedia's text size and colour): the option's label with its state, since the input itself is often styled away.
      if (el.tagName === 'INPUT' || el.tagName === 'SELECT') {
        const label = el.labels && el.labels[0];
        if (el.closest('[data-riggy-hidden]') || !(label ? shown(label) : shown(el))) continue;
        const name = (label ? visibleText(label) : el.getAttribute('aria-label') || '').replace(/\s+/g, ' ').trim();
        const text = el.tagName === 'SELECT' ? (name ? name + ': ' : '') + ((el.selectedOptions[0] || {}).text || '').trim() + ' ▾' : (el.type === 'radio' ? (el.checked ? '◉ ' : '○ ') : (el.checked ? '☑ ' : '☐ ')) + name;
        if (text.trim().length > 2 && !seen.has(text)) { seen.add(text); out.push({ text }); }
        continue;
      }
      if (el.closest('[data-riggy-hidden]') || (el.parentElement && el.parentElement.closest('a, button'))) continue;
      if (!shown(el) || (el.checkVisibility && !el.checkVisibility({ opacityProperty: true, visibilityProperty: true }))) continue;
      const href = el.tagName === 'A' && /^https?:/.test(el.href) ? el.href : '';
      const text = (visibleText(el).replace(/\s+/g, ' ').trim() || (href && (el.getAttribute('aria-label') || el.title) || '')).replace(/\s+/g, ' ').trim();
      if (!text || text.length > 60 || seen.has(text + '|' + href)) continue;
      seen.add(text + '|' + href);
      out.push({ text, address: href || null });
    }
    return out;
  };
  document.querySelectorAll('[data-riggy-nav]').forEach(e => e.removeAttribute('data-riggy-nav'));
  const navs = [];
  for (const nav of document.querySelectorAll('nav, [role=navigation]')) {
    if (roots.some(r => r.contains(nav)) || (nav.parentElement && nav.parentElement.closest('nav, [role=navigation]')) || nav.closest('footer, [role=contentinfo], [data-riggy-hidden]')) continue;
    const found = items([nav]);
    if (!found.length) continue;
    const by = nav.getAttribute('aria-labelledby');
    const label = (nav.getAttribute('aria-label') || (by && document.getElementById(by) && document.getElementById(by).innerText) || '').replace(/\s+/g, ' ').trim();
    nav.setAttribute('data-riggy-nav', navs.length);
    navs.push({ label, entries: found });
  }
  return { top: items(roots), others: navs };
}
