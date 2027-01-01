// Scrolls most of a window further, in the part of the page that scrolls.
down => {
  const page = document.scrollingElement;
  const scrolls = element => element.scrollHeight > element.clientHeight + 10;
  const size = element => element.clientWidth * element.clientHeight;
  const parts = [...document.querySelectorAll("*")].filter(element => scrolls(element) && /auto|scroll/.test(getComputedStyle(element).overflowY));
  const part = scrolls(page) ? page : parts.sort((a, b) => size(b) - size(a))[0];
  if (!part) return "the page does not scroll";
  part.scrollBy({ top: (down ? 0.8 : -0.8) * part.clientHeight, behavior: "instant" });
  return `at ${Math.round(part.scrollTop)} of ${part.scrollHeight - part.clientHeight} pixels`;
}
