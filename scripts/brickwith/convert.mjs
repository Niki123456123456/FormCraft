import { Mesh, MeshStandardMaterial, Vector3 } from 'three';
import { LDrawLoader } from 'three/addons/loaders/LDrawLoader.js';
import { LDrawConditionalLineMaterial } from 'three/addons/materials/LDrawConditionalLineMaterial.js';
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js';
import { GLTFExporter } from 'three/addons/exporters/GLTFExporter.js';

// GLTFExporter uses the browser FileReader API even for binary output.
globalThis.FileReader ??= class {
  async readAsArrayBuffer(blob) {
    this.result = await blob.arrayBuffer();
    this.onloadend();
  }
};

export async function convert({ id, name, page, source, code, dependencies }, text, color = '#FFFFFF') {
  const mpd = text.replaceAll('\r', '').replaceAll('\\', '/')
    // Keep the referenced name when the exporter adds a second FILE header.
    .replace(/^(0 FILE .+)\n0 FILE .+$/gm, '$1')
    .replace(/^(?:0 FILE |1 ).+$/gm, line => line.trimEnd().toLowerCase().replace(/^0 file /, '0 FILE '));
  // LDrawLoader can skip missing subparts. Require a self-contained model.
  const files = new Set([...mpd.matchAll(/^0 FILE (.+)$/gm)].map(m => m[1].trim().toLowerCase()));
  for (const line of mpd.split('\n')) {
    if (!line.startsWith('1 ')) continue;
    const name = line.trim().split(/\s+/).slice(14).join(' ').toLowerCase();
    if (!files.has(name)) throw new Error('Fehlendes LDraw-Teil: ' + name);
  }

  const loader = new LDrawLoader();
  // Avoid the expensive edge smoothing pass on large studded baseplates.
  loader.smoothNormals = (mpd.match(/^1 /gm) ?? []).length < 500;
  // Preserve embedded 48/ paths instead of resolving them under p/48/.
  loader.setFileMap(Object.fromEntries([...files].map(name => [name, name])));
  loader.setConditionalLineMaterial(LDrawConditionalLineMaterial);
  const model = await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(Error('LDraw-Import blockiert')), 15000);
    loader.parse(mpd, value => { clearTimeout(timer); resolve(value); },
      error => { clearTimeout(timer); reject(error); });
  });
  model.rotation.x = -Math.PI;
  model.scale.setScalar(0.0004); // 1 LDraw unit = 0.4 mm, glTF uses metres.
  model.updateMatrixWorld(true);
  const parts = [];
  model.traverse(obj => {
    // Omit the viewer's edge lines, keeping the shaded surfaces.
    if (!obj.isMesh) return;
    const geometry = obj.geometry.clone().applyMatrix4(obj.matrixWorld);
    // Baking a reflection into the non-indexed triangles reverses winding.
    if (obj.matrixWorld.determinant() < 0) {
      for (const attr of Object.values(geometry.attributes)) {
        for (let i = 0; i < attr.count; i += 3) {
          const x = attr.getX(i), y = attr.getY(i), z = attr.getZ(i);
          attr.copyAt(i, attr, i + 1);
          attr.setXYZ(i + 1, x, y, z);
        }
      }
    }
    parts.push(geometry);
  });
  if (!parts.length) throw new Error('Keine Geometrie gefunden.');
  const geometry = mergeGeometries(parts);
  const mesh = new Mesh(geometry, new MeshStandardMaterial({ color, roughness: 0.35 }));
  mesh.name = id + ' ' + name;
  mesh.userData = {
    source, page, code, dependencies,
    credits: [...new Set(mpd.match(/^0 (?:Author:|!LICENSE) .+$/gm))],
  };

  if (!geometry.attributes.position.array.every(Number.isFinite) ||
      !geometry.attributes.normal.array.every(Number.isFinite)) throw Error('Ungültige Geometrie');
  const glb = await new GLTFExporter().parseAsync(mesh, { binary: true });
  return new Uint8Array(glb);
}
