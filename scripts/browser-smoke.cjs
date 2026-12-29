// Run after `trunk build`. Requires Playwright (npm install --no-save playwright).
// Optional: PLAYWRIGHT_MODULE, CHROME_PATH, SMOKE_OUTPUT environment variables.
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || 'playwright');
const fs = require('node:fs');
const path = require('node:path');
const http = require('node:http');
const assert = require('node:assert/strict');
const root = path.resolve(__dirname, '..', process.env.SMOKE_DIST || 'dist');
const output = process.env.SMOKE_OUTPUT || '/tmp/formcraft-smoke';
fs.mkdirSync(output, { recursive: true });
const server = http.createServer((req, res) => {
  const url = new URL(req.url, 'http://localhost');
  if (url.pathname === '/favicon.ico') { res.writeHead(204).end(); return; }
  const file = path.resolve(root, '.' + decodeURIComponent(url.pathname === '/' ? '/index.html' : url.pathname));
  if (!file.startsWith(root + path.sep)) { res.writeHead(403).end(); return; }
  fs.readFile(file, (error, data) => {
    if (error) { res.writeHead(404).end(); return; }
    res.setHeader('Content-Type', file.endsWith('.wasm') ? 'application/wasm' : file.endsWith('.js') ? 'text/javascript' : file.endsWith('.html') ? 'text/html' : 'application/octet-stream');
    res.end(data);
  });
});
(async () => {
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  const browser = await chromium.launch({
    executablePath: process.env.CHROME_PATH,
    headless: true,
    slowMo: 100,
    args: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--enable-webgl'],
  });
  try {
    const page = await browser.newPage({ viewport: { width: 1360, height: 900 }, deviceScaleFactor: 1 });
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    page.on('console', message => {
      console.log(`[browser ${message.type()}] ${message.text()}`);
      if (message.type() === 'error' || /%cERROR%c/.test(message.text())) errors.push(message.text());
    });
    await page.goto(`http://127.0.0.1:${server.address().port}`);
    await page.waitForSelector('#formcraft[data-ready]', { timeout: 120000 });
    await page.waitForSelector('#loading', { state: 'detached' });
    await page.waitForTimeout(1500);
    await page.screenshot({ path: path.join(output, '01-empty.png') });
    console.log('Importing fixture');
    const chooser = page.waitForEvent('filechooser', { timeout: 30000 });
    await page.mouse.click(1265, 30);
    await (await chooser).setFiles(path.resolve(__dirname, '../tests/fixtures/assembly.glb'));
    console.log('Confirming import');
    await page.getByRole('button', { name: 'Ok', exact: true }).click();
    await page.waitForTimeout(4000);
    await page.screenshot({ path: path.join(output, '02-imported.png') });
    console.log('Checking camera controls');
    const clip = { x: 450, y: 260, width: 500, height: 360 };
    async function renderingStats(png) {
      return page.evaluate(async base64 => {
        const bitmap = await createImageBitmap(await (await fetch(`data:image/png;base64,${base64}`)).blob());
        const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
        const ctx = canvas.getContext('2d');
        ctx.drawImage(bitmap, 0, 0);
        const { data } = ctx.getImageData(0, 0, bitmap.width, bitmap.height);
        let green = 0, light = 0, black = 0;
        for (let i = 0; i < data.length; i += 4) {
          const [r, g, b] = data.subarray(i, i + 3);
          if (g > 70 && g > r * 1.12 && g > b * 1.04) green++;
          if (Math.min(r, g, b) > 160 && Math.max(r, g, b) - Math.min(r, g, b) < 10) light++;
          if (Math.max(r, g, b) < 20) black++;
        }
        return { green, light, black };
      }, png.toString('base64'));
    }
    async function setRendering(wireframe) {
      await page.mouse.click(740, 85);
      await page.waitForTimeout(300);
      await page.screenshot({ path: path.join(output, 'rendering-menu.png') });
      await page.mouse.click(740, wireframe ? 164 : 125);
      await page.waitForTimeout(1500);
    }
    const materialView = await page.screenshot({ clip });
    await setRendering(true);
    const wireView = await page.screenshot({ clip });
    await page.screenshot({ path: path.join(output, '02-wireframe.png') });
    const materialStats = await renderingStats(materialView);
    const wireStats = await renderingStats(wireView);
    console.log('Rendering stats', { materialStats, wireStats });
    assert(materialStats.green > 500, 'Material rendering must show the source color');
    assert(wireStats.green < materialStats.green / 20 && wireStats.light > materialStats.green * 0.9,
      'Opaque materials must keep solid light gray faces in wireframe mode');
    assert(wireStats.black > 200, 'Wireframe must show black mesh edges over the gray faces');
    await setRendering(false);
    assert(materialView.equals(await page.screenshot({ clip })), 'Switching back must restore the original material view');
    const cubeBefore = await page.screenshot({ clip });
    // The brick browser occupies the rightmost 220 px at this window size.
    await page.mouse.move(1030, 205);
    await page.mouse.down();
    await page.mouse.move(910, 245, { steps: 12 });
    await page.mouse.up();
    await page.waitForTimeout(600);
    const cubeAfter = await page.screenshot({ clip });
    assert(!cubeBefore.equals(cubeAfter), 'Dragging the cube must rotate the viewport, including outside its bounds');
    await page.waitForTimeout(500);
    assert(cubeAfter.equals(await page.screenshot({ clip })), 'Releasing a cube drag must keep its orientation without snapping');
    const before = await page.screenshot({ clip });
    await page.mouse.move(710, 450);
    await page.mouse.down();
    await page.mouse.move(840, 510, { steps: 15 });
    await page.mouse.up();
    await page.waitForTimeout(1000);
    const after = await page.screenshot({ clip });
    assert(!before.equals(after), 'Orbit must visibly change the viewport');
    await page.mouse.wheel(0, -250);
    await page.waitForTimeout(1000);
    const zoomed = await page.screenshot({ clip });
    assert(!after.equals(zoomed), 'Zoom must visibly change the viewport');
    await page.screenshot({ path: path.join(output, '03-orbit-zoom.png') });
    await page.mouse.click(524, 85);
    await page.waitForTimeout(1000);
    await page.mouse.click(1310, 85);
    await page.waitForTimeout(1000);
    await page.mouse.click(524, 85);
    await page.waitForTimeout(1000);
    await page.mouse.click(1044, 170);
    await page.waitForTimeout(2500);
    await page.screenshot({ path: path.join(output, '04-orthographic.png') });
    // Measure the fixture itself: a pan must follow the pointer, rather than
    // throwing the model off screen when FixedVertical scaling is active.
    async function modelCenter() {
      const png = await page.screenshot({ clip: { x: 270, y: 280, width: 900, height: 560 } });
      return page.evaluate(async base64 => {
        const blob = await (await fetch(`data:image/png;base64,${base64}`)).blob();
        const bitmap = await createImageBitmap(blob);
        const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
        const ctx = canvas.getContext('2d');
        ctx.drawImage(bitmap, 0, 0);
        const { data } = ctx.getImageData(0, 0, bitmap.width, bitmap.height);
        let x = 0, y = 0, count = 0;
        for (let i = 0; i < data.length; i += 4) {
          const [r, g, b] = data.subarray(i, i + 3);
          if (g > 70 && g > r * 1.12 && g > b * 1.04) {
            x += (i / 4) % bitmap.width;
            y += Math.floor(i / 4 / bitmap.width);
            count++;
          }
        }
        return { x: x / count, y: y / count, count };
      }, png.toString('base64'));
    }
    async function checkPan(button, shift, dx, dy) {
      console.log(`Checking orthographic pan: ${button}, shift=${shift}`);
      const before = await modelCenter();
      assert(before.count > 500, 'Fixture must be visible before panning');
      await page.mouse.move(730, 480);
      // Discard the synthetic jump from the toolbar before starting a drag.
      await page.waitForTimeout(300);
      if (shift) await page.keyboard.down('Shift');
      await page.mouse.down({ button });
      await page.mouse.move(730 + dx, 480 + dy, { steps: 20 });
      // Let input smoothing settle while the pointer is held, before inertia.
      await page.waitForTimeout(600);
      const after = await modelCenter();
      await page.mouse.up({ button });
      if (shift) await page.keyboard.up('Shift');
      assert(after.count > 500, 'Orthographic pan must keep the fixture visible');
      assert(Math.abs(after.x - before.x - dx) < 6, `Pan X must follow pointer: ${after.x - before.x} vs ${dx}`);
      assert(Math.abs(after.y - before.y - dy) < 6, `Pan Y must follow pointer: ${after.y - before.y} vs ${dy}`);
      console.log(`Pan followed pointer: ${(after.x - before.x).toFixed(1)} × ${(after.y - before.y).toFixed(1)} px`);
      await page.waitForTimeout(600);
    }
    await checkPan('left', true, 80, 40);
    await page.mouse.wheel(0, 160);
    await page.waitForTimeout(1000);
    await checkPan('middle', false, -80, -40);
    await page.screenshot({ path: path.join(output, '04-orthographic-pan.png') });
    // Expand the scene and assembly, then select the named cube subtree.
    await page.mouse.click(34, 173);
    await page.waitForTimeout(1500);
    await page.mouse.click(52, 211);
    await page.waitForTimeout(1500);
    await page.mouse.click(120, 250);
    await page.waitForTimeout(300);
    await page.screenshot({ path: path.join(output, '05-hierarchy.png') });
    // Re-import the same geometry with a translucent material, at the same
    // initial framing, to compare surface opacity with the opaque wireframe.
    const fixture = fs.readFileSync(path.resolve(__dirname, '../tests/fixtures/assembly.glb'));
    const jsonLength = fixture.readUInt32LE(12);
    const document = JSON.parse(fixture.subarray(20, 20 + jsonLength).toString());
    document.materials[0].alphaMode = 'BLEND';
    document.materials[0].pbrMetallicRoughness.baseColorFactor[3] = 0.2;
    const json = Buffer.from(JSON.stringify(document));
    const padded = Buffer.concat([json, Buffer.alloc((4 - json.length % 4) % 4, 32)]);
    const header = Buffer.from(fixture.subarray(0, 20));
    const bin = fixture.subarray(20 + jsonLength);
    header.writeUInt32LE(20 + padded.length + bin.length, 8);
    header.writeUInt32LE(padded.length, 12);
    const translucentFixture = path.join(output, 'translucent.glb');
    fs.writeFileSync(translucentFixture, Buffer.concat([header, padded, bin]));
    await page.reload();
    await page.waitForSelector('#formcraft[data-ready]', { timeout: 120000 });
    await page.waitForTimeout(1500);
    const translucentChooser = page.waitForEvent('filechooser', { timeout: 30000 });
    await page.mouse.click(1265, 30);
    await (await translucentChooser).setFiles(translucentFixture);
    await page.getByRole('button', { name: 'Ok', exact: true }).click();
    await page.waitForTimeout(4000);
    await setRendering(true);
    const translucentView = await page.screenshot({ clip });
    await page.screenshot({ path: path.join(output, '06-translucent-wireframe.png') });
    const brightness = await page.evaluate(async images => {
      const pixels = await Promise.all(images.map(async base64 => {
        const bitmap = await createImageBitmap(await (await fetch(`data:image/png;base64,${base64}`)).blob());
        const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
        const ctx = canvas.getContext('2d');
        ctx.drawImage(bitmap, 0, 0);
        return ctx.getImageData(0, 0, bitmap.width, bitmap.height).data;
      }));
      let opaque = 0, translucent = 0, count = 0;
      for (let i = 0; i < pixels[0].length; i += 4) {
        const [r, g, b] = pixels[0].subarray(i, i + 3);
        if (Math.min(r, g, b) > 160 && Math.max(r, g, b) - Math.min(r, g, b) < 10) {
          opaque += (r + g + b) / 3;
          translucent += (pixels[1][i] + pixels[1][i + 1] + pixels[1][i + 2]) / 3;
          count++;
        }
      }
      return { opaque: opaque / count, translucent: translucent / count };
    }, [wireView.toString('base64'), translucentView.toString('base64')]);
    console.log('Wireframe brightness', brightness);
    assert(brightness.translucent > 45 && brightness.translucent < brightness.opaque * 0.75,
      'Only translucent source materials must produce translucent gray surfaces');
    assert.deepEqual(errors, [], 'Browser must have no JavaScript or engine errors');
    console.log(`Browser smoke passed. Screenshots: ${output}`);
  } finally { await browser.close(); server.close(); }
})().catch(error => { console.error(error); server.close(); process.exitCode = 1; });
