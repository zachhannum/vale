// Clicks through the prototype and saves a picture after each step, to screens/proto-<step>-<theme>.png.
// Usage: node proto-shots.js [stone|fog] [scale]
// It needs Playwright, or playwright-core and Google Chrome. The steps use the mouse, as a person does.
let pw; try { pw = require("playwright"); } catch { pw = require("playwright-core"); }
const { chromium } = pw;
const path = require("path");
const theme = process.argv[2] || "stone", scale = +(process.argv[3] || 1);
const url = "file://" + path.join(__dirname, "proto.html") + "?theme=" + theme;

(async () => {
  const args = ["--allow-file-access-from-files", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"];
  const browser = await chromium.launch({ args }).catch(() => chromium.launch({ args, channel: "chrome" }));
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: scale });
  page.on("pageerror", e => console.error("page error:", e.message));
  page.on("console", m => { if (m.type() === "error") console.error("console:", m.text()); });
  const shot = async name => { await page.waitForTimeout(250); const f = `screens/proto-${name}-${theme}.png`; await page.screenshot({ path: f }); console.log(f); };
  const center = async sel => { const b = await page.locator(sel).first().boundingBox(); return [b.x + b.width / 2, b.y + b.height / 2]; };
  const drag = async (from, to, steps = 12) => { await page.mouse.move(...from); await page.mouse.down(); await page.mouse.move(...to, { steps }); };

  await page.goto(url);
  await page.waitForFunction(() => typeof GLOBE !== "undefined" && GLOBE.ready, null, { timeout: 60000 });
  await page.mouse.move(560, 330);
  await shot("1-brush");

  // Drag the Relief slider in the dock, and turn the globe with the right button.
  const rel = await page.locator('.stk [data-p="relief"] .atr').boundingBox();
  await drag([rel.x + rel.width * .6, rel.y + 11], [rel.x + rel.width * .9, rel.y + 11]); await page.mouse.up();
  await page.mouse.move(700, 500); await page.mouse.down({ button: "right" }); await page.mouse.move(560, 440, { steps: 10 }); await page.mouse.up({ button: "right" });
  await page.mouse.move(640, 300);
  await shot("2-turned");

  // Open the mode list and search.
  await page.click(".set2 .pick"); await page.keyboard.type("ri");
  await shot("3-modes");
  await page.click('#modes .mrow[data-mode="Ridge"]');

  // Pin Hardness, hide the Rivers, and pick the Rivers layer.
  await page.click('.stk [data-p="hard"] .apin');
  await page.hover('.lyr[data-layer="Rivers"]'); await page.click('[data-eye="Rivers"]');
  await shot("4-pinned");

  // Select, in the flat view, with the table.
  await page.click('[data-tool="select"]'); await page.click('[data-act="flat"]');
  await page.hover('.lyr[data-layer="Realms"]'); await page.click('[data-eye="Realms"]'); await page.click('.lyr[data-layer="Realms"]');
  await page.click('[data-act="table"]');
  const sel = await page.evaluate(() => { const r = PLACES.realms[9], k = S.flat.k, ih = VIS.h * k, iw = ih * (FX[1] - FX[0]) / (FX[3] - FX[2]);
    return [VIS.x + (VIS.w - iw) / 2 + (r.lon - FX[0]) / (FX[1] - FX[0]) * iw, VIS.y + (VIS.h - ih) / 2 + (FX[3] - r.lat) / (FX[3] - FX[2]) * ih]; });
  await page.mouse.click(...sel);
  await shot("5-select");

  // Drag the rail to the top edge, back on the globe with the brush.
  await page.click('[data-act="globe"]'); await page.click('[data-tool="sculpt"]');
  const rail = await page.locator(".rail2").boundingBox();
  await drag([rail.x + rail.width / 2, rail.y + 4], [760, 70]);
  await shot("6-rail-drag");
  await page.mouse.up(); await page.mouse.move(700, 420);
  await shot("7-rail-top");

  // Drag the Layers panel to a split below the brush panel, then the Style tab over the canvas.
  const tab = await center('.dk-left .dt[data-tab="layers"]');
  const right = await page.locator(".dk-right").boundingBox();
  await drag(tab, [right.x + right.width / 2, right.y + right.height * .62], 20);
  await shot("8-dock-drag");
  await page.mouse.up();
  await page.click('.dt[data-tab="style"]');
  await drag(await center('.dt[data-tab="style"]'), [520, 520], 20); await page.mouse.up();
  await page.mouse.move(700, 300);
  await shot("9-docked");

  // The Atlas workspace, and the world menu.
  await page.click('.tbar [data-act="space:atlas"]');
  await shot("10-atlas");
  await page.click('.tbar [data-act="space:world"]'); await page.click('.tbar [data-act="menu"]');
  await shot("11-menu");
  await browser.close();
})();
