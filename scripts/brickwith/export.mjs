// Node.js 20+ and curl. Run npm ci in this directory before first use.
import { mkdir } from 'node:fs/promises';
import { bricks, download, save } from './catalog.mjs';
import { convert } from './convert.mjs';

const page = 'https://www.brickwith.com/en/parts/Technical-Pin/3673?color_id=091&view=3d';
const partNumber = new URL(page).pathname.split('/').at(-1);
// Brickwith embeds the product data in escaped Next.js JSON.
const html = (await download(page)).replaceAll('\\"', '"');
const path = html.match(/"model_3d_url":"(products_mpd\/[\w.-]+\.mpd)"/)?.[1];
const color = html.match(/"color_id":"091","color_hex_value":"(#[\da-f]{6})"/i)?.[1];
if (!path || !color) throw new Error('Modell oder Farbe 091 auf Brickwith nicht gefunden.');
const source = 'https://file.brickwith.com/' + path;
const mpd = (await download(source)).replaceAll('\r', '');
if (!/^0 FILE 3673\.dat$/im.test(mpd)) throw new Error('Teil 3673 fehlt in der MPD-Datei.');

const glb = await convert({ id: partNumber, name: 'Technical Pin', page, source }, mpd, color);
await mkdir(bricks, { recursive: true });
await save(new URL(partNumber + '.glb', bricks), glb);
