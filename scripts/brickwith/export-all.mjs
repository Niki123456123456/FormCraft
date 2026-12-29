// Run with Node.js 20+ and curl after npm ci in scripts/brickwith.
import { readFile, readdir } from 'node:fs/promises';
import { bricks, listParts, save } from './catalog.mjs';
import { convert } from './convert.mjs';
import { completeModel } from './ldraw.mjs';

const report = new URL('catalog.json', import.meta.url);
const previous = new Map();
try {
  for (const part of JSON.parse(await readFile(report, 'utf8'))) previous.set(part.id, part);
} catch (error) {
  if (error.code !== 'ENOENT') throw error;
}
const fromCache = process.argv.includes('--from-cache');
if (fromCache && !previous.size) throw Error('Kein Katalog vorhanden');
const parts = fromCache ? [...previous.values()] : await listParts();
const existing = new Set(await readdir(bricks));
const rebuild = process.argv.includes('--rebuild');
const queue = parts.filter(part => {
  if (fromCache) return part.status === 'failed' && part.id !== part.code &&
    /^[a-z0-9_-]+$/i.test(part.id) && !existing.has(part.id + '.glb');
  if (!existing.has(part.id + '.glb') || rebuild) return true;
  const old = previous.get(part.id);
  if (old?.code === part.code && old.status !== 'failed') {
    part.source = old.source;
    part.dependencies = old.dependencies;
  }
  part.status = 'existing';
  return false;
});
const checkpoint = () => save(report, JSON.stringify(parts, null, 2) + '\n');
await checkpoint();
console.log(parts.length, 'Einträge, davon', queue.length, 'offen');
let done = 0, failed = parts.filter(p => p.status === 'failed' && !queue.includes(p)).length;
async function worker() {
  while (queue.length) {
    const part = queue.shift();
    try {
      delete part.dependencies;
      const text = await completeModel(part, fromCache);
      const glb = await convert(part, text);
      await save(new URL(part.id + '.glb', bricks), glb);
      part.status = 'saved';
      delete part.error;
    } catch (error) {
      part.error = error.message.slice(0, 400);
      part.status = 'failed';
      failed++;
      console.warn(part.id, part.error);
    }
    if (++done % 100 === 0) {
      console.log(done, 'bearbeitet,', failed, 'Fehler');
      await checkpoint();
    }
  }
}
await Promise.all(Array.from({ length: 5 }, worker));
await checkpoint();
console.log(parts.length - failed, 'GLBs,', failed, 'Fehler. Details in', report.pathname);
if (failed) process.exitCode = 1;
