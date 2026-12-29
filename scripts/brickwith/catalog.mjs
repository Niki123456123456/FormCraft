import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { mkdir, readFile, writeFile, rename } from 'node:fs/promises';

export const cache = new URL('.cache/', import.meta.url);
export const bricks = new URL('../../bricks/', import.meta.url);
const catalog = 'https://www.brickwith.com/en/parts/all?orderKey=item_no&orderDirection=desc';

export async function download(url) {
  const { stdout } = await promisify(execFile)('curl', [
    '-fsSL', '--proto', '=https', '--max-time', '60', '--retry', '2', url
  ], { encoding: 'utf8', maxBuffer: 32 * 1024 * 1024 });
  return stdout;
}

// Brickwith floors the converted unit price to cents. Use exact decimal
// multiplication so floating-point errors cannot drop an extra cent.
function euroPrice(usd, rate) {
  const [whole, fraction = ''] = String(usd).split('.');
  const [units, decimals = ''] = rate.split('.');
  const product = BigInt(whole + fraction) * BigInt(units + decimals);
  const scale = 10n ** BigInt(fraction.length + decimals.length);
  return Number(product * 100n / scale) / 100;
}

export async function listParts() {
  await mkdir(cache, { recursive: true });
  await mkdir(bricks, { recursive: true });
  // Reassemble the Next.js data stream before parsing rows split across chunks.
  const html = await download(catalog);
  const data = [...html.matchAll(/__next_f\.push\((\[1,.*?\])\)<\/script>/gs)]
    .map(m => JSON.parse(m[1])[1]).join('');
  const rates = JSON.parse(data.match(/"ratesArr":(\[[^\]]*\])/)?.[1] ?? '[]');
  const rate = rates.find(item => item.currency === 'EUR')?.rate;
  if (!/^\d+(\.\d+)?$/.test(rate) || Number(rate) <= 0 ||
      Number(rates.find(item => item.currency === 'USD')?.rate) !== 1)
    throw Error('Kein gültiger USD/EUR-Kurs bei Brickwith');
  console.log('Brickwith: 1 USD = ' + rate + ' EUR');
  const categories = new Map([...data.matchAll(/"category_id":"([^"]+)","category_pid":"[^"]*","i_sort_weight":"[^"]*","category_name":"([^"]+)"/g)]
    .map(m => [m[1], m[2]]));
  const row = data.split('\n').find(line => line.includes('"part_sub_count"') && line.includes('"main_ldraw_id"'));
  if (!row) throw Error('Kein Teilekatalog gefunden');
  const entries = JSON.parse(row.slice(row.indexOf(':') + 1));
  const seen = new Set();
  return entries.map(([code, part]) => {
    const id = part.main_ldraw_id || code;
    if (![id, code].every(s => /^[a-z0-9_-]+$/i.test(s)) || seen.has(id.toLowerCase()))
      throw Error('Ungültige oder doppelte Teilenummer: ' + id);
    seen.add(id.toLowerCase());
    const category = encodeURIComponent((categories.get(part.category_id) || 'all')
      .trim().replaceAll('&', 'and').replace(/[,，/\[\]]/g, '').replace(/\s+/g, '-'));
    const page = 'https://www.brickwith.com/en/parts/' + category + '/' + id + '?view=3d';
    const source = 'https://file.brickwith.com/products_mpd/' + code.replace(/^(GDS|WCN)-/, '') + '.mpd';
    const price = Number(part.min_price);
    const maxPrice = Number(part.max_price);
    if (!Number.isFinite(price) || price <= 0 || !Number.isFinite(maxPrice) || maxPrice < price)
      throw Error('Ungültiger Stückpreis für ' + code);
    return {
      id, code, name: part.part_name, page, source,
      price: euroPrice(part.min_price, rate),
      maxPrice: euroPrice(part.max_price, rate),
      currency: 'EUR',
    };
  });
}

export async function save(file, content) {
  const temp = new URL(file.href + '.tmp');
  await writeFile(temp, content);
  await rename(temp, file);
}

export async function getModel(part) {
  const file = new URL(part.code + '.mpd', cache);
  try { return await readFile(file, 'utf8'); }
  catch (error) { if (error.code !== 'ENOENT') throw error; }
  let text;
  try {
    text = await download(part.source);
  } catch (error) {
    // Some articles have a different file name, or no 3D view at all.
    const html = (await download(part.page)).replaceAll('\\"', '"');
    const path = html.match(/"model_3d_url":"(products_mpd\/[\w.-]+\.mpd)"/)?.[1];
    if (!path || path.endsWith('/undefined.mpd')) {
      if (!html.includes('"model_3d_url":')) throw error;
      part.source = null;
      throw Error('Kein 3D-Modell auf der Produktseite');
    }
    if (part.source.endsWith('/' + path)) throw error;
    part.source = 'https://file.brickwith.com/' + path;
    text = await download(part.source);
  }
  if (!/^[134] /m.test(text)) throw Error('Keine LDraw-Geometrie');
  await save(file, text);
  return text;
}
