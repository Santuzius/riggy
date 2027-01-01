// The text of the page as Markdown, found in three ways: by Defuddle, by Readability, and as the whole page without its menus. Riggy chooses between them.
() => {
  const address = location.href;
  const markdown = (html) => Defuddle.createMarkdownContent(html, address);
  const NOISE = /cookie|consent|gdpr|usercentrics|borlabs|klaro|cmp[-_]|onetrust|ccm-|skip-?link/i;
  // Each way gets a copy of its own, without what is hidden and without banners: otherwise Readability takes a question about cookies for the article.
  const copy = () => {
    const page = document.cloneNode(true);
    // Links without text would vanish. They get their label, or the one around them if they are the only link there: the bars of a chart with which shops let one choose a range are such links.
    for (const link of page.querySelectorAll('a[href]')) {
      if ((link.textContent || '').trim() || link.querySelector('img[alt]:not([alt=""])')) continue;
      const around = link.parentElement;
      const label = link.getAttribute('aria-label') || link.title || (around && around.querySelectorAll('a').length === 1 && around.getAttribute('aria-label')) || '';
      if (label.trim()) link.appendChild(page.createTextNode(label.trim()));
    }
    // The marked pictures keep their place, whatever kind of element they are.
    for (const picture of page.querySelectorAll('[data-riggy-picture]')) {
      const stand = page.createElement('img');
      stand.setAttribute('src', 'riggy-picture:' + picture.getAttribute('data-riggy-picture'));
      stand.setAttribute('alt', 'picture');
      stand.setAttribute('width', '400');
      stand.setAttribute('height', '400');
      const around = picture.parentElement;
      (around && around.tagName === 'PICTURE' ? around : picture).replaceWith(stand);
    }
    // Markdown has no way to write these, so their whole markup would stay, such as that of footnotes.
    for (const element of page.querySelectorAll('sup, sub')) {
      const plain = page.createElement(element.tagName);
      plain.textContent = element.textContent;
      element.replaceWith(plain);
    }
    for (const element of page.querySelectorAll('[data-riggy-hidden], [role=dialog], [role=alertdialog], video, audio, picture source, canvas')) element.remove();
    for (const element of page.querySelectorAll('[id], [class]')) {
      if (NOISE.test(element.id + ' ' + (element.getAttribute('class') || ''))) element.remove();
    }
    return page;
  };
  const tried = (way) => {
    try { return { content: way() || '' }; } catch (error) { return { content: '', error: String(error) }; }
  };
  let sidebars = 0;
  const whole = () => {
    const page = copy();
    // A menu leaves a mark, in whose place Riggy puts its entries.
    for (const menu of page.querySelectorAll('[data-riggy-nav]')) {
      const stand = page.createElement('p');
      stand.textContent = 'RPNAV' + menu.getAttribute('data-riggy-nav');
      menu.replaceWith(stand);
    }
    for (const element of page.querySelectorAll('script, style, noscript, svg, template, iframe, link, meta, nav, header, footer, [role=navigation], [role=banner], [role=contentinfo]')) element.remove();
    // A sidebar holds facts as often as not, such as the price and the licence in a shop. It goes only if it is nearly empty or mostly links.
    const size = (element) => (element.textContent || '').replace(/\s+/g, '').length;
    for (const sidebar of page.querySelectorAll('aside, [role=complementary]')) {
      const linked = [...sidebar.querySelectorAll('a')].reduce((sum, link) => sum + size(link), 0);
      if (size(sidebar) < 30 || linked > 0.6 * size(sidebar)) { sidebar.remove(); sidebars++; }
    }
    return page.body ? markdown(page.body.innerHTML) : '';
  };
  const footer = () => {
    const parts = [...copy().querySelectorAll('footer, [role=contentinfo]')].filter((part) => !part.closest('article, main') && !part.parentElement.closest('footer, [role=contentinfo]'));
    for (const part of parts) for (const element of part.querySelectorAll('script, style, noscript, svg, template, iframe')) element.remove();
    return parts.map((part) => markdown(part.innerHTML)).join('\n\n');
  };
  return {
    defuddle: tried(() => new Defuddle(copy(), { url: address, markdown: true }).parse().content),
    readability: tried(() => { const article = new Readability(copy()).parse(); return article && article.content && markdown(article.content); }),
    whole: tried(whole),
    footer: tried(footer).content,
    dropped_sidebars: sidebars,
  };
}
