// Reload every catalogued GLB and check that its triangles have finite coordinates.
import { readFile } from 'node:fs/promises';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { bricks } from './catalog.mjs';

const parts = JSON.parse(await readFile(new URL('catalog.json', import.meta.url), 'utf8'));
const loader = new GLTFLoader();
let valid = 0, missing = 0, invalid = 0;
for (const part of parts) {
  try {
    const bytes = await readFile(new URL(part.id + '.glb', bricks));
    if (bytes.toString('ascii', 0, 4) !== 'glTF' || bytes.readUInt32LE(4) !== 2 ||
        bytes.readUInt32LE(8) !== bytes.length) throw Error('GLB-Header fehlerhaft');
    const { scene } = await loader.parseAsync(new Uint8Array(bytes).buffer, '');
    const mesh = scene.children[0];
    const { position, normal } = mesh.geometry.attributes;
    if (!mesh.isMesh || !position.count || position.count % 3 || normal.count !== position.count ||
        !position.array.every(Number.isFinite) || !normal.array.every(Number.isFinite) ||
        !mesh.userData.name.startsWith(part.id + ' ')) throw Error('Mesh fehlerhaft');
    valid++;
  } catch (error) {
    if (error.code === 'ENOENT') missing++;
    else invalid++;
    console.warn(part.id, part.error || error.message);
  }
}
console.log({ valid, missing, invalid });
if (invalid || missing) process.exitCode = 1;
