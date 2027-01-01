// What every plugin gets as its second argument.
() => {
  // The text in one line.
  const clean = (text) => String(text ?? '').replace(/[​­]/g, '').replace(/\s+/g, ' ').trim();
  // What can be read in an element, or in the first one in it that fits a selector, also if it is folded; empty if there is none.
  const text = (element, selector) => {
    const found = selector ? element?.querySelector(selector) : element;
    return found ? clean(found.innerText) || clean(found.textContent) : '';
  };
  // The text of a piece of HTML, such as a title with "&amp;" in it.
  const plain = (html) => text(new DOMParser().parseFromString(String(html ?? ''), 'text/html').body);
  const sleep = (milliseconds) => new Promise((done) => setTimeout(done, milliseconds));
  // The answer of an address. With `body` it is sent as JSON. Waits and asks again when there were too many requests.
  const answer = async (address, body) => {
    const options = body === undefined ? {} : { method: 'POST', headers: { 'Content-Type': 'application/json', Accept: 'application/json' }, body: JSON.stringify(body) };
    for (let time = 1; ; time++) {
      const got = await fetch(address, options);
      if (got.status === 429 && time < 3) { await sleep(3000 * time); continue; }
      if (!got.ok) throw new Error(`${address} answers with error ${got.status}`);
      return got;
    }
  };
  const json = async (address, body) => (await answer(address, body)).json();
  const parsed = async (address, kind) => new DOMParser().parseFromString(await (await answer(address)).text(), kind);
  const html = (address) => parsed(address, 'text/html');
  const xml = (address) => parsed(address, 'text/xml');
  // What `work` returns for each of these, a few at a time.
  const each = async (things, work, atOnce = 4) => {
    const results = [];
    let next = 0;
    const worker = async () => { while (next < things.length) { const place = next++; results[place] = await work(things[place]); } };
    await Promise.all(Array.from({ length: atOnce }, worker));
    return results;
  };
  // The day of a point in time, which may also be a number of seconds or milliseconds. Other words stay as they are.
  const day = (time) => {
    if (typeof time === 'number') return new Date(time < 1e11 ? time * 1000 : time).toISOString().slice(0, 10);
    const words = clean(time);
    return /^\d{4}-\d\d-\d\d[T ]/.test(words) ? words.slice(0, 10) : words;
  };
  const link = (words, address) => `[${clean(words).replace(/[[\]]/g, '\\$&')}](${new URL(address, location.href).href.replace(/[ ()|]/g, encodeURIComponent).replace(/\(/g, '%28').replace(/\)/g, '%29')})`;
  // A Markdown table of objects with the same keys, which become its head. Columns without any content are left out.
  const table = (rows) => {
    const names = [...new Set(rows.flatMap(Object.keys))].filter((name) => rows.some((row) => clean(row[name])));
    const line = (cells) => `| ${cells.map((cell) => clean(cell).replace(/\|/g, '\\|')).join(' | ')} |`;
    return [line(names), `|${'---|'.repeat(names.length)}`, ...rows.map((row) => line(names.map((name) => row[name])))].join('\n');
  };
  // Rows with nothing but a link, from links in a page. Of several to the same address only the first counts.
  const links = (elements) => {
    const rows = new Map();
    for (const element of elements) {
      const address = element.getAttribute('href');
      if (!rows.has(address) && text(element).length > 3) rows.set(address, { Job: link(text(element), address) });
    }
    return [...rows.values()];
  };
  // What the script of a job portal returns. An empty list may also mean that the portal has changed, so the page is read like any other then. `total` is how many jobs there are if not all were read.
  const jobs = (portal, rows, total = rows.length) => {
    if (!rows.length) return { text: null, notes: [`${portal}'s own list has no jobs for this address, so this is the page itself`] };
    const found = total > rows.length ? `the first ${rows.length} of ${total}` : `all ${rows.length}`;
    return { text: table(rows), notes: [`${found} jobs from ${portal}'s own list${total > rows.length ? '. Words or filters in the address narrow it down' : ''}`] };
  };
  return { clean, text, plain, sleep, json, html, xml, each, day, link, links, table, jobs };
}
