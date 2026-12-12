/* The Atlas page: a sheet with the map frame of the Inner Sea, its legend, and a locator globe. */
const EXT = [-78, 2, 14, 64], IMG = [1400, 1081];

// The extent of the main frame on the locator globe, as a dark red outline.
function locator(d) {
  const r = d / 2, pts = [];
  const vis = 0.809, lo0 = -38 - 40 * vis, lo1 = -38 + 40 * vis;
  for (const [la, lo] of [...Array(9)].map((_, i) => [64, lo0 + (lo1 - lo0) * i / 8]).concat([...Array(9)].map((_, i) => [64 - 50 * i / 8, lo1]), [...Array(9)].map((_, i) => [14, lo1 - (lo1 - lo0) * i / 8]), [...Array(9)].map((_, i) => [14 + 50 * i / 8, lo0])))
    { const p = ortho(la, lo, r, r, r); pts.push(`${p.x.toFixed(1)},${p.y.toFixed(1)}`); }
  return `<svg style="position:absolute;inset:0" width="${d}" height="${d}"><polygon points="${pts.join(" ")}" fill="none" stroke="#a3302a" stroke-width="1.3"/></svg>`;
}

// The cities of the inset frame, whose extent is 46° to 28° W and 24.5° to 38° N.
function inset(w, h, top) {
  const E = [-46, -28, 24.5, 38], ih = w * 612 / 700;
  let s = "";
  for (const c of PLACES.cities) {
    const x = (c.lon - E[0]) / (E[1] - E[0]) * w, y = top + (E[3] - c.lat) / (E[3] - E[2]) * ih;
    if (x < 6 || y < 6 || x > w - 60 || y > h - 10) continue;
    s += `<span class="msym${c.capital ? " capital" : ""}" style="left:${x}px;top:${y}px"></span><span class="mlab${c.capital ? " capital" : ""}" style="left:${x + 6}px;top:${y - 6}px">${c.name}</span>`;
  }
  return s;
}

function page(vis) {
  // The page: A3 landscape, 420 by 297 mm, centered on the board.
  // The page fits the free space right of the rail.
  const S = Math.min(2, (vis.w - 56 - 40) / 420), PW = 420 * S, PH = 297 * S;
  const PX = vis.x + 56 + (vis.w - 56 - PW) / 2, PY = vis.y + (vis.h - PH) / 2 + 20;
  const mm = v => v * S;
  const F = { x: 12, y: 12, w: 286, h: 273 }, fw = mm(F.w), fh = mm(F.h);
  const k = Math.max(fw / IMG[0], fh / IMG[1]), iw = IMG[0] * k, ih = IMG[1] * k, ix = (fw - iw) / 2, iy = (fh - ih) / 2;
  const proj = (lat, lon) => ({ x: ix + (lon - EXT[0]) / (EXT[1] - EXT[0]) * iw, y: iy + (EXT[3] - lat) / (EXT[3] - EXT[2]) * ih });
  const frac = (fx, fy) => ({ x: ix + fx * iw, y: iy + fy * ih });

  // The labels of the map frame: seas and realms at their deepest points, then the cities around their symbols.
  const L = MAP_LABELS["atlas-map"], boxes = [], out = [];
  const hit = b => boxes.some(o => b.x < o.x + o.w && o.x < b.x + b.w && b.y < o.y + o.h && o.y < b.y + b.h);
  const inside = b => b.x > 4 && b.y > 4 && b.x + b.w < fw - 4 && b.y + b.h < fh - 4;
  L.water.forEach(([x, y], i) => { const p = frac(x, y), n = i ? "Inner Sea" : "Western Ocean", w = tw(n, "italic 15px InstSerif") * 1.2;
    const b = { x: p.x - w / 2, y: p.y - 10, w, h: 20 }; if (!inside(b)) return; boxes.push(b); out.push(`<span class="msea" style="left:${p.x}px;top:${p.y}px">${n}</span>`); });
  L.realms.forEach(([n, x, y]) => { const p = frac(x, y), w = tw(n, "italic 13px InstSerif") * 1.2;
    const b = { x: p.x - w / 2, y: p.y - 9, w, h: 18 }; if (!inside(b) || hit(b)) return; boxes.push(b); out.push(`<span class="mrealm" style="left:${p.x}px;top:${p.y}px">${n}</span>`); });
  const cities = PLACES.cities.map(c => ({ ...c, p: proj(c.lat, c.lon) })).filter(c => c.p.x > 8 && c.p.y > 8 && c.p.x < fw - 8 && c.p.y < fh - 8);
  for (const c of cities) { boxes.push({ x: c.p.x - 4, y: c.p.y - 4, w: 8, h: 8 }); out.push(`<span class="msym${c.capital ? " capital" : ""}" style="left:${c.p.x}px;top:${c.p.y}px"></span>`); }
  for (const c of cities.sort((a, b) => b.capital - a.capital)) {
    const w = tw(c.name, c.capital ? "650 10.5px Inst" : "500 9.5px Inst") + 2, h = 12;
    for (const [dx, dy] of [[6, -h / 2], [-6 - w, -h / 2], [-w / 2, -h - 4], [-w / 2, 4]]) {
      const b = { x: c.p.x + dx, y: c.p.y + dy, w, h };
      if (!inside(b) || hit(b)) continue; boxes.push(b); out.push(`<span class="mlab${c.capital ? " capital" : ""}" style="left:${b.x}px;top:${b.y}px">${c.name}</span>`); break;
    }
  }
  // The graticule, every 10 degrees, with labels outside the top and left edges.
  let lines = "", edges = "";
  for (let lon = -70; lon <= 0; lon += 10) { const x = proj(0, lon).x; if (x < 16 || x > fw - 16 || Math.abs(x - fw / 2) < 22) continue;
    lines += `<line x1="${x}" y1="0" x2="${x}" y2="${fh}"/>`; edges += `<span class="glab" style="left:${mm(F.x) + x}px;top:${mm(F.y) - 11}px;transform:translateX(-50%)">${Math.abs(lon)}°W</span>`; }
  for (let lat = 20; lat <= 60; lat += 10) { const y = proj(lat, 0).y; if (y < 12 || y > fh - 12) continue;
    lines += `<line x1="0" y1="${y}" x2="${fw}" y2="${y}"/>`; edges += `<span class="glab" style="left:${mm(F.x) - 4}px;top:${mm(F.y) + y}px;transform:translate(-100%,-50%)">${lat}°N</span>`; }

  const RC = mm(306), RCW = mm(102);
  const sym = (cls) => `<span style="position:relative;width:16px;height:10px;display:inline-block"><span class="msym ${cls}" style="left:8px;top:5px"></span></span>`;
  return `
  <div class="paper" style="left:${PX}px;top:${PY}px;width:${PW}px;height:${PH}px">
    <div class="frame" style="left:${mm(F.x)}px;top:${mm(F.y)}px;width:${fw}px;height:${fh}px">
      <img src="assets/atlas-map.png" style="left:${ix}px;top:${iy}px;width:${iw}px;height:${ih}px">
      <svg style="position:absolute;inset:0" width="${fw}" height="${fh}"><g stroke="rgba(40,40,40,.25)" stroke-width=".6">${lines}</g></svg>
      ${out.join("")}
    </div>
    ${edges}
    <div style="position:absolute;left:${RC}px;top:${mm(12)}px;width:${RCW}px">
      <div class="ttl">The Inner Sea</div><div class="sub">and the realms of its shores</div>
      <div class="lg" style="margin-top:${mm(12)}px"><h5>Legend</h5>
        <div class="li">${sym("capital")}Seat of a realm</div><div class="li">${sym("")}City</div>
        <div class="li"><svg width="16" height="10"><path d="M1 7c4-5 7 2 14-3" fill="none" stroke="#3e76a8" stroke-width="1.4"/></svg>River</div>
        <div class="li"><svg width="16" height="10"><path d="M1 5h14" stroke="#604e80" stroke-width="1.6" stroke-dasharray="1.6 2" stroke-linecap="round"/></svg>Border</div>
      </div>
      <div class="lg" style="margin-top:${mm(8)}px"><h5>Elevation</h5>
        <div class="ck">${["#68845c", "#809664", "#a4aa76", "#beb484", "#b2966e", "#927660", "#a49890", "#e8e6e2"].map(c => `<i style="background:${c}"></i>`).join("")}</div>
        <div class="cv"><span>0</span><span>1,000</span><span>2,500</span><span>4,500 m</span></div>
      </div>
      <div class="lg" style="margin-top:${mm(9)}px"><h5>Aldmere</h5>
        <div style="position:relative;width:${mm(52)}px;height:${mm(52)}px"><img src="assets/world-globe.png" style="width:100%;height:100%;border-radius:50%">${locator(mm(52))}</div>
      </div>
    </div>
    <div style="position:absolute;left:${RC}px;top:${mm(268)}px;width:${mm(49)}px" class="lg">
      <div class="sbar"><i></i><i></i><i></i><i></i></div><div class="cv"><span>0</span><span>500</span><span>1,000 km</span></div>
    </div>
    <svg style="position:absolute;left:${mm(398)}px;top:${mm(262)}px" width="20" height="32" viewBox="0 0 20 32"><path d="M10 2l6 24-6-4.5L4 26z" fill="#2a2722"/><path d="M10 2v19.5L4 26z" fill="#f4f0e7" stroke="#2a2722" stroke-width=".8"/><text x="10" y="31.5" font-size="6.5" text-anchor="middle" fill="#2a2722" font-family="Inst" font-weight="600">N</text></svg>
  </div>
  <div class="selbox" style="left:${PX + mm(F.x)}px;top:${PY + mm(F.y)}px;width:${fw}px;height:${fh}px">
    ${[[0, 0], [50, 0], [100, 0], [0, 50], [100, 50], [0, 100], [50, 100], [100, 100]].map(([a, b]) => `<i style="left:${a}%;top:${b}%"></i>`).join("")}
  </div>

`;
}


// The pages of the atlas, with the page on selected.
const PAGES = [["The known world", "page-1.png"], ["Inner Sea", "atlas-map.png"], ["Iskari Steppe", "page-3.png"], ["Southern Reach", "page-4.png"]];
const PAGES_PANEL = on => `<div class="dh"><span class="dt on">Pages</span></div>
    <div class="pgs">${PAGES.map(([n, img], i) =>
      `<div class="pg${i === on ? " on" : ""}" data-page="${i}"><div class="sheet"><i style="background-image:url(assets/${img})"></i><b></b><u></u></div><span>${n}</span></div>`).join("")}</div>`;
// The panel of the selected map frame.
const FRAME_PANEL = `<div class="dh"><span class="dt on">Frame</span><span class="dt">Projection</span><span class="dt">Layers</span><span class="dt">Labels</span></div>
      <div class="group"><div class="vrow"><span class="vl">Map</span><span class="vv">Inner Sea</span><span class="t3">${ic("down", "sm")}</span></div>
        <div class="vrow"><span class="vl">Scale</span><span class="vv">1 : 20,400,000</span></div></div>
      <div class="group"><div class="vrow"><span class="vl">Graticule</span><span class="vv"><span class="sw on"></span></span></div>
        <div class="vrow"><span class="vl">Every</span><span class="vv">10°</span></div><div class="vrow"><span class="vl">Labels</span><span class="vv">Top, left</span><span class="t3">${ic("down", "sm")}</span></div></div>
      <div class="group"><div class="vrow"><span class="vl">Neatline</span><span class="vv"><span class="sw on"></span></span></div>
        ${aps("Width", 20, "0.5 pt", 0)}<div class="vrow"><span class="vl">Color</span><span class="vv"><span class="swatch" style="width:16px;height:16px;border-radius:5px;background:#2b2a27"></span></span></div></div>
      <div class="group">${["Position", "Border", "Frame break"].map(n => `<div class="vrow"><span class="vl" style="color:var(--t1)">${n}</span><span class="vv t3">${ic("right", "sm")}</span></div>`).join("")}</div>`;
