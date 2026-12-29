import { readFile } from 'node:fs/promises';
import { listParts, save } from './catalog.mjs';

const file = new URL('catalog.json', import.meta.url);
const parts = JSON.parse(await readFile(file, 'utf8'));
const live = new Map((await listParts()).map(part => [part.code, part]));

const updated = parts.map(({ id, code, name, ...metadata }) => {
  const item = live.get(code);
  if (!item) throw Error('Kein aktueller Preis für ' + code);
  const { price, maxPrice, currency } = item;
  return { id, code, name, ...metadata, price, maxPrice, currency };
});

await save(file, JSON.stringify(updated, null, 2) + '\n');
console.log(updated.length, 'Stückpreise aktualisiert');
