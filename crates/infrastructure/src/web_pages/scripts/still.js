// Makes the page ready for its pictures: what floats over it goes, since it would cover something in every part, and pictures that load late are waited for. Returns how high the page is.
async () => {
  const size = (element) => (element.innerText || '').length;
  const all = size(document.body);
  for (const element of document.querySelectorAll('body *')) {
    const position = getComputedStyle(element).position;
    if (position === 'sticky') element.style.setProperty('position', 'static', 'important');
    // Some websites are as a whole in such an element.
    if (position === 'fixed' && size(element) < all / 2) element.style.setProperty('display', 'none', 'important');
  }
  for (const element of [document.documentElement, document.body]) element.style.setProperty('overflow', 'visible', 'important');
  const style = document.createElement('style');
  style.textContent = '*, *::before, *::after { animation-play-state: paused !important; transition: none !important; scroll-behavior: auto !important; }';
  document.head.append(style);
  const pictures = [...document.images].filter((picture) => !picture.complete || picture.loading === 'lazy');
  for (const picture of pictures) picture.loading = 'eager';
  const arrived = Promise.all(pictures.map((picture) => picture.decode().catch(() => {})));
  await Promise.race([Promise.all([arrived, document.fonts.ready]), new Promise((done) => setTimeout(done, 6000))]);
  return Math.ceil(Math.max(document.documentElement.scrollHeight, document.body.scrollHeight));
}
