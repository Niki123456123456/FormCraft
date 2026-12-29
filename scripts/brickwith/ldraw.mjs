import { readFile } from 'node:fs/promises';
import { setTimeout as delay } from 'node:timers/promises';
import { cache, download, getModel, save } from './catalog.mjs';

const pending = new Map();
let nextRequest = 0;

async function fetchLDraw(url) {
  for (let attempt = 0; ; attempt++) {
    const start = Math.max(Date.now(), nextRequest);
    nextRequest = start + 1100;
    await delay(start - Date.now());
    try { return await download(url); }
    catch (error) {
      if (attempt || !error.message.includes('error: 429')) throw error;
      nextRequest = Date.now() + 60000;
    }
  }
}

async function resolveFile(name) {
  if (!/^(?:(?:s|48|8)\/)?[a-z0-9._-]+\.dat$/.test(name))
    throw Error('Ungültiger LDraw-Verweis: ' + name);
  const local = new URL('ldraw-' + name.replace('/', '_') + '.json', cache);
  try { return JSON.parse(await readFile(local, 'utf8')); }
  catch (error) { if (error.code !== 'ENOENT') throw error; }
  if (process.argv.includes('--from-cache')) throw Error('LDraw-Datei nicht verfügbar: ' + name);
  const paths = /^s\/|^\d{3,}/.test(name) ? ['parts', 'p'] : ['p', 'parts'];
  for (const dir of ['official', 'unofficial'].flatMap(set => paths.map(path => set + '/' + path))) {
    const url = 'https://library.ldraw.org/library/' + dir + '/' + name;
    try {
      const text = await fetchLDraw(url);
      if (!/^0 /m.test(text)) continue;
      await save(local, JSON.stringify({ url, text }));
      return { url, text };
    } catch (error) {
      if (!error.message.includes('404')) throw error;
    }
  }
  throw Error('LDraw-Datei nicht verfügbar: ' + name);
}

export async function completeModel(part, cachedRoot = false) {
  let text;
  if (!cachedRoot) {
    try {
      text = await getModel(part);
    } catch (error) {
      // A published MPD URL can return 404. Only fall back to an exact LDraw ID.
      if (part.id === part.code || !error.message.includes('error: 404')) throw error;
    }
  }
  // Brickwith lists 53400 as the second LDraw ID for 2827.
  const number = ({ '19482': '19482-f1', '2827': '53400' })[part.id] ?? part.id;
  if (!text) {
    const name = number.toLowerCase() + '.dat';
    const root = await resolveFile(name);
    part.source = root.url;
    text = `1 16 0 0 0 1 0 0 0 1 0 0 0 1 ${name}\n0 FILE ${name}\n${root.text}`;
  }
  // An otherwise empty MPD may refer to a vendor-only name. Preserve placement.
  if (part.id !== part.code && !/^0 FILE /m.test(text) && text.match(/^[134] /gm)?.length === 1) {
    text = text.replace(/^(1 .+ )\S+\.dat\s*$/im, (_, placement) => placement + number + '.dat\n');
  }
  const files = new Set();
  const required = new Set();
  function scan(data) {
    const normalized = data.replaceAll('\r', '').replaceAll('\\', '/');
    for (const line of normalized.split('\n')) {
      if (line.startsWith('0 FILE ')) files.add(line.slice(7).trim().toLowerCase());
      if (line.startsWith('1 ')) required.add(line.trim().split(/\s+/).slice(14).join(' ').toLowerCase());
    }
  }
  scan(text);
  // Set iteration includes transitive references added by scan().
  for (const name of required) {
    if (files.has(name)) continue;
    if (!pending.has(name)) pending.set(name, resolveFile(name));
    const file = await pending.get(name);
    (part.dependencies ??= []).push(file.url);
    const section = '\n0 FILE ' + name + '\n' + file.text;
    scan(section);
    text += section;
  }
  return text;
}
