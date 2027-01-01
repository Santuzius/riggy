// What the text of a page cannot say: its pictures, each marked with its number, and how much text stands where.
// A symbol counts as a picture only if it is alone in the cell of a table, where it is the content.
() => {
  const isHidden = (element) => element.closest('[data-riggy-hidden]') !== null;
  const words = (text) => (text || '').replace(/\s+/g, ' ').trim();
  // What a symbol is called in the page's own code, such as "check" in the class "lucide-check".
  const codeName = (element) => {
    const source = (element.getAttribute('src') || '').split(/[?#]/)[0];
    if (source && !source.startsWith('data:')) return source.split('/').pop().replace(/\.\w+$/, '');
    const use = element.querySelector('use');
    const target = use && (use.getAttribute('href') || use.getAttribute('xlink:href'));
    if (target) return target.split('#').pop();
    const named = element.getAttribute('data-icon');
    if (named) return named;
    // Drawn as the shape of a file.
    const style = getComputedStyle(element);
    const file = (style.maskImage + ' ' + style.backgroundImage).match(/url\("?(?!data:)[^")]*?([^/")?#]+)\.(?:svg|png|webp|gif)/);
    if (file) return file[1];
    const classes = (element.getAttribute('class') || '').split(/\s+/);
    const match = classes.map((name) => name.match(/^(?:lucide|tabler-icon|icon|fa|bi|mdi|octicon|ti|ph)-(.+)$/)).find(Boolean);
    return match ? match[1] : '';
  };
  const label = (element) => {
    const title = element.querySelector(':scope > title');
    return words(element.getAttribute('alt') || element.getAttribute('aria-label') || (title && title.textContent) || element.getAttribute('title'));
  };
  const SYMBOLS = 'img, svg, i, [role=img], [class*=icon]';
  const pictures = [];
  const mark = (element, text) => {
    const box = element.getBoundingClientRect();
    element.setAttribute('data-riggy-picture', pictures.length);
    pictures.push({ text: text.slice(0, 120), top: Math.max(0, Math.round(box.top + scrollY)) });
  };
  for (const cell of document.querySelectorAll('td, th, [role=cell], [role=gridcell]')) {
    if (isHidden(cell) || words(cell.innerText)) continue;
    const symbol = [...cell.querySelectorAll(SYMBOLS)].find((element) => element.getBoundingClientRect().width > 4);
    if (symbol) mark(symbol, label(symbol) || label(cell) || codeName(symbol));
  }
  let symbols = 0;
  let videos = 0;
  for (const element of document.querySelectorAll('img, svg, canvas, video, [role=img]')) {
    const around = element.parentElement;
    if (element.hasAttribute('data-riggy-picture') || (around && around.closest('svg, [role=img], [data-riggy-picture]')) || isHidden(element)) continue;
    const box = element.getBoundingClientRect();
    if (box.width < 5 || box.height < 5) continue;
    if (element.tagName === 'VIDEO') videos++;
    else if (Math.min(box.width, box.height) < 48) symbols++;
    else mark(element, label(element));
  }
  // What an agent could use.
  const seen = (selector) => [...document.querySelectorAll(selector)].filter((element) => !isHidden(element) && element.checkVisibility({ visibilityProperty: true })).length;
  const buttons = seen('button, input[type=button], input[type=submit], input[type=image], [role=button]');
  const fields = seen('input:not([type=button], [type=submit], [type=image], [type=hidden]), select, textarea, [contenteditable=""], [contenteditable=true]');
  // Letters by their place on the page.
  const letters = { text: 0, menus: 0, footer: 0, sidebars: 0, banners: 0, hidden: 0 };
  const NOISE = /cookie|consent|gdpr|usercentrics|borlabs|klaro|cmp[-_]|onetrust|ccm-|skip-?link/i;
  const places = new Map();
  const place = (element) => {
    if (!element || element === document.documentElement) return 'text';
    if (places.has(element)) return places.get(element);
    let found;
    const role = element.getAttribute('role');
    const names = element.id + ' ' + (element.getAttribute('class') || '');
    if (element.hasAttribute('data-riggy-hidden')) found = 'hidden';
    else {
      const above = place(element.parentElement);
      if (above !== 'text') found = above;
      else if (role === 'dialog' || role === 'alertdialog' || NOISE.test(names)) found = 'banners';
      else if (element.tagName === 'FOOTER' || role === 'contentinfo') found = 'footer';
      else if (element.tagName === 'NAV' || element.tagName === 'HEADER' || role === 'navigation' || role === 'banner') found = 'menus';
      else if (element.tagName === 'ASIDE' || role === 'complementary') found = 'sidebars';
      else found = 'text';
    }
    places.set(element, found);
    return found;
  };
  const walker = document.createTreeWalker(document.body || document.documentElement, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const parent = node.parentElement;
    if (!parent || parent.closest('script, style, noscript, template')) continue;
    const size = node.textContent.replace(/[^\p{L}\p{N}]+/gu, '').length;
    if (size) letters[place(parent)] += size;
  }
  return { pictures, symbols, videos, fields, buttons, letters };
}
