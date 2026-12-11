/* The parts that each screen shares: the themes, the title bar, the amount bar, the limits strip, the layers, and the map labels. */
const Q = new URLSearchParams(location.search);
const THEME = Q.get("theme") || "stone", OS = Q.get("os") || "mac";
document.body.className = "t-" + THEME;
const W = document.getElementById("w");

// Text widths for the label placement, in the fonts of the labels.
const ctx = document.createElement("canvas").getContext("2d");
const tw = (s, font) => (ctx.font = font, ctx.measureText(s).width);

/* Orthographic projection of assets/world-globe.png: center 32° W, 18° N. */
function ortho(lat, lon, cx, cy, r) {
  const d = Math.PI / 180, la0 = 18 * d, lo0 = -32 * d, la = lat * d, lo = lon * d;
  const z = Math.sin(la0) * Math.sin(la) + Math.cos(la0) * Math.cos(la) * Math.cos(lo - lo0);
  return { x: cx + r * Math.cos(la) * Math.sin(lo - lo0), y: cy - r * (Math.cos(la0) * Math.sin(la) - Math.sin(la0) * Math.cos(la) * Math.cos(lo - lo0)), z };
}
function mapLabels(cx, cy, r, avoid, realms = false) {
  const boxes = [...avoid], out = [];
  const hit = b => boxes.some(o => b.x < o.x + o.w && o.x < b.x + b.w && b.y < o.y + o.h && o.y < b.y + b.h);
  for (const g of realms ? PLACES.realms : []) {
    const p = ortho(g.lat, g.lon, cx, cy, r);
    if (p.z < 0.5) continue;
    const w = tw(g.name, "italic 15px InstSerif") * 1.14 + 8, b = { x: p.x - w / 2, y: p.y - 9, w, h: 18 };
    if (hit(b)) continue;
    boxes.push(b); out.push(`<span class="rlabel" style="left:${p.x}px;top:${p.y}px">${g.name}</span>`);
  }
  const cities = PLACES.cities.map(c => ({ ...c, p: ortho(c.lat, c.lon, cx, cy, r) })).filter(c => c.p.z > 0.28);
  for (const c of cities) { boxes.push({ x: c.p.x - 5, y: c.p.y - 5, w: 10, h: 10 }); out.push(`<span class="city${c.capital ? " capital" : ""}" style="left:${c.p.x}px;top:${c.p.y}px"></span>`); }
  for (const c of cities.sort((a, b) => b.capital - a.capital)) {
    const w = tw(c.name, c.capital ? "650 12px Inst" : "500 11px Inst") + 2, h = 14;
    for (const [dx, dy] of [[7, -h / 2], [-7 - w, -h / 2], [-w / 2, -h - 6], [-w / 2, 6]]) {
      const b = { x: c.p.x + dx, y: c.p.y + dy, w, h };
      if (hit(b)) continue;
      boxes.push(b); out.push(`<span class="plabel${c.capital ? " capital" : ""}" style="left:${b.x}px;top:${b.y}px">${c.name}</span>`); break;
    }
  }
  return out.join("");
}

const SEATS = new Set(PLACES.realms.map(r => r.seat));
PLACES.cities.forEach(c => { c.capital = SEATS.has(c.name); });
const FLAT = "assets/world-flat.png";
const sym = {
  pts: `<svg width="24" height="18"><circle cx="12" cy="9" r="3.4" fill="#f6f1e4" stroke="#17171a" stroke-width="1.2"/></svg>`,
  line: (c, dash) => `<svg width="24" height="18"><path d="M3 12c5-7 8 2 18-6" fill="none" stroke="${c}" stroke-width="1.8" ${dash ? `stroke-dasharray="${dash}"` : ""} stroke-linecap="round"/></svg>`,
  poly: c => `<svg width="24" height="18"><rect x="4" y="3.5" width="16" height="11" rx="3" fill="${c}" fill-opacity=".5" stroke="${c}" stroke-width="1.2"/></svg>`,
};
const th = (f, pos) => `<span class="th" style="background-image:url(${FLAT});background-position:${pos};filter:${f}"></span>`;
const LAYERS = [
  ["Cities", `<span class="sy">${sym.pts}</span>`, "48"],
  ["Roads", `<span class="sy">${sym.line("#cf8f6a")}</span>`, "212", 1],
  ["Rivers", `<span class="sy">${sym.line("#5aa5dc")}</span>`, "96"],
  ["Borders", `<span class="sy"><svg width="24" height="18"><path d="M3 12c5-7 8 2 18-6" fill="none" stroke="#3b3a44" stroke-width="3" stroke-linecap="round" opacity=".55"/><path d="M3 12c5-7 8 2 18-6" fill="none" stroke="#f1ebfb" stroke-width="1.6" stroke-dasharray="2 2"/></svg></span>`, "31"],
  ["Realms", `<span class="sy">${sym.poly("#c9a66b")}</span>`, "14", 1],
  ["Coast sketch", th("grayscale(1) contrast(1.6) brightness(1.2)", "30% 40%"), "", 1],
  ["Rainfall", th("grayscale(1) sepia(1) hue-rotate(170deg) saturate(2.4)", "60% 50%"), "", 1],
  ["Height", th("", "36% 42%"), "", 0, 1],
];


// The amount control of the toolkit: a bar filled to the value, with a scale along its foot and a notch at the value.
// Drag anywhere on it to change the value, relative to where it was. Click the value to type.
// With a pressure band, the pale part is the span that pen pressure covers, from its least to the value.
function bar(label, v, val, opts = {}) {
  const ticks = Array.from({ length: 21 }, (_, i) => `<i style="left:${i * 5}%"${i % 5 ? "" : ' class="M"'}></i>`).join("");
  return `<div class="bar${opts.small ? " sm" : ""}" style="${opts.w ? `width:${opts.w}px` : ""}">
    ${opts.pmin != null ? `<span class="fill" style="width:${opts.pmin}%"></span><span class="band" style="left:${opts.pmin}%;width:${v - opts.pmin}%"></span>` : `<span class="fill" style="width:${v}%"></span>`}
    <span class="scale">${ticks}</span><span class="notch" style="left:${v}%"></span>
    <span class="bl">${opts.pen ? ic("pen", "sm") : ""}${label}</span><span class="bv">${val}</span></div>`;
}
const glyphUD = up => `<svg width="20" height="14" viewBox="0 0 20 14" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><path d="M1 13l5-7 3 3 4-7 6 11"/>${up ? '<path d="M16 6V1M14 3l2-2 2 2"/>' : '<path d="M16 1v5M14 4l2 2 2-2"/>'}</svg>`;

function titlebar(space) {
  const winctl = OS !== "mac" ? `<div class="flex" style="height:40px;margin-left:6px">${["min", "max", "close"].map(n => `<span style="width:44px;height:40px;display:flex;align-items:center;justify-content:center;color:var(--t2)">${ic(n)}</span>`).join("")}</div>` : "";
  return `<div class="tbar">
    ${OS === "mac" ? `<div class="flex" style="gap:8px;padding:0 10px 0 14px">${["#ff5f57", "#febc2e", "#28c840"].map(c => `<i style="width:12px;height:12px;border-radius:50%;background:${c}"></i>`).join("")}</div>` : `<span class="ib sm" style="margin-left:8px">${ic("list")}</span>`}
    <span class="ib sm">${ic("panelL")}</span>
    <span class="world">Aldmere<span class="t3">${ic("down", "sm")}</span></span>
    <div class="seg sm"><span class="${space === "world" ? "on" : ""}">World</span><span class="${space === "atlas" ? "on" : ""}">Atlas</span></div>
    <span class="grow"></span>
    <span class="ib sm" style="margin-right:${OS === "mac" ? 10 : 0}px">${ic("panelR")}</span>${winctl}
  </div>`;
}

const RAMP = "linear-gradient(90deg, #1e3244 0%, #3a5e74 25%, #7ea8b6 39%, #96babe 42.8%, #68845c 42.9%, #a4aa76 48%, #b2966e 58%, #927660 68%, #a49890 78%, #e8e6e2 90%, #f4f3f0 100%)";
function limits() {
  // The heights of the world, −6,000 to 8,000 m. The floor is off, and the ceiling is at 4,500 m.
  const ceil = (4500 + 6000) / 14000 * 100;
  return `<div class="limits"><div class="lr2" style="background:${RAMP}"><span class="out" style="left:${ceil}%;right:0"></span>
      <span class="brk l off" style="left:0"></span><span class="brk r" style="left:${ceil}%"></span></div>
    <div class="ll"><span style="left:0" class="t3">No floor</span><span style="left:${ceil}%">4,500 m</span></div></div>`;
}


// The rows of the layer list. A hidden layer shows a crossed eye, and the active layer shows its eye as a target for the pen.
function layerRows(active = "Height", shown = []) {
  return LAYERS.map(([n, s, ct, off]) => {
    off = off && !shown.includes(n);
    const sel = n === active;
    return `<div class="lyr${off ? " off" : ""}${sel ? " sel" : ""}">${s}<span class="nm">${n}</span>${off ? `<span class="ey">${ic("eyeoff", "sm")}</span>` : sel ? `<span class="ey">${ic("eye", "sm")}</span>` : ""}</div>`;
  }).join("");
}

/* The hairline slider: a row with the label and the value, and a thin track with a small thumb along its foot. */
function hs(label, v, val) {
  return `<div class="hs"><div class="hst"><span>${label}</span><b>${val}</b></div><div class="hsk"><span style="width:${v}%"></span><i style="left:${v}%"></i></div></div>`;
}
// The same slider in a capsule, for the settings of the active tool.
function hchip(label, v, val, w) {
  return `<div class="hchip" style="width:${w}px"><div class="hst"><span>${label}</span><b>${val}</b></div><div class="hsk"><span style="width:${v}%"></span><i style="left:${v}%"></i></div></div>`;
}

/* The window: the canvas fills it, the docks are inset panels, the tools are a rail at the left edge of the canvas,
   and the settings of the active tool are a capsule level with the active tool. */
const L = { TB: 40, M: 8, LW: 248, RW: 300 };
function shell(o) {
  const { TB, M, LW, RW } = L;
  const vis = { x: M + LW + M, y: TB, r: 1440 - M - RW - M, b: 900 - (o.bottom ? M + o.bottomH + M : 0) };
  vis.w = vis.r - vis.x; vis.h = vis.b - vis.y;
  const btn = t => t === "|" ? '<span class="sep2"></span>' : `<span class="ib${t.includes("!") ? " on" : ""}${t.includes("*") ? " flyout" : ""}">${ic(t.replace(/[*!]/g, ""))}</span>`;
  W.innerHTML = `
    <div class="cvs" style="left:0;top:0;right:0;bottom:0">${o.canvas(vis)}</div>
    <div class="glass rail2" style="left:${vis.x + 4}px;top:${TB + 10}px">${o.tools.map(btn).join("")}${o.pinned ? `<span class="sep2"></span>${o.pinned}` : ""}<span class="sep2"></span>${["undo", "redo"].map(btn).join("")}</div>
    ${o.settings ? `<div class="glass flex set2" style="left:${vis.x + 62}px;top:${TB + 10}px">${o.settings}</div>` : ""}
    ${o.view ? `<div class="glass flex" style="left:${vis.r - 4}px;transform:translateX(-100%);top:${vis.b - 48}px;height:36px;padding:0 4px;gap:0">${o.view}</div>` : ""}
    ${titlebar(o.space).replace('class="tbar"', 'class="tbar clear"')}
    <div class="slab dock2" style="left:${M}px;top:${TB}px;bottom:${M}px;width:${LW}px">${o.left}</div>
    <div class="slab dock2" style="left:${1440 - M - RW}px;top:${TB}px;bottom:${M}px;width:${RW}px">${o.right}</div>
    ${o.bottom ? `<div class="slab dock2" style="left:${vis.x}px;width:${vis.w}px;bottom:${M}px;height:${o.bottomH}px">${o.bottom}</div>` : ""}`;
  // The settings capsule sits level with the active tool.
  const on = W.querySelector(".rail2 .ib.on"), set = W.querySelector(".set2");
  if (on && set) { const b = on.getBoundingClientRect(); set.style.top = `${b.top + b.height / 2 - set.offsetHeight / 2}px`; }
  return vis;
}
const WORLD_TOOLS = ["hand", "|", "sculpt*", "|", "line", "polygon*", "point", "|", "select", "vertex", "split", "|", "measure"];
const VIEW = flat => `<span class="ib sm${flat ? "" : " on"}">${ic("globe")}</span><span class="ib sm${flat ? " on" : ""}">${ic("flat")}</span><span class="sep2 h"></span><span class="ib sm">${ic("minus")}</span><span class="ib sm">${ic("plus")}</span>`;
const LAYERS_PANEL = (active, shown) => `<div class="dh"><span class="dt on">Layers</span><span class="grow"></span><span class="coll">All layers${ic("down", "sm")}</span></div><div style="padding:2px 0">${layerRows(active, shown)}</div>`;

/* The slider of the app (vale-shell pad/number.rs), at desktop size: a capsule track filled to the value, a round knob
   inside the track 4 px from its edges, the value in its own field, and a pin that puts the slider on the rail. */
function aps(label, v, val, pin) {
  return `<div class="aps"><span class="al">${label}</span>${pin != null ? `<span class="apin${pin ? " on" : ""}">${ic("pin", "sm")}</span>` : ""}
    <span class="atr"><span class="afl" style="width:calc(${v}% - ${v / 100 * 22}px + 22px)"></span><i style="left:calc(${v}% - ${v / 100 * 22}px + 11px)"></i></span>
    <span class="avl">${val}</span></div>`;
}
// A pinned slider on the rail: vertical, with the value above and the label below, as in the tool column of the iPad.
function vsl(label, v, val) {
  return `<div class="vsl"><span class="vv2">${val}</span><span class="vtr"><span class="vfl" style="height:calc(${v}% - ${v / 100 * 22}px + 22px)"></span><i style="bottom:calc(${v}% - ${v / 100 * 22}px + 11px)"></i></span><span class="vl2">${label}</span></div>`;
}
