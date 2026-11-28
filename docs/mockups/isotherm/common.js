/* Shared data, state, and components of the Isotherm mockups. */
/* ---------- Data from assets/*.json. gen/sync.py writes this block. ---------- */
/*DATA-BEGIN*/
const HYPSO = [0.003, 0.003, 0.003, 0.005, 0.01, 0.005, 0.011, 0.018, 0.018, 0.023, 0.033, 0.024, 0.023, 0.043, 0.032, 0.041, 0.052, 0.035, 0.035, 0.039, 0.081, 0.07, 0.068, 0.099, 0.106, 0.107, 0.121, 0.127, 0.145, 0.175, 0.243, 0.408, 0.986, 2.425, 4.476, 6.344, 7.706, 10.244, 13.318, 15.741, 18.97, 20.202, 22.636, 22.322, 22.668, 21.888, 21.37, 23.021, 23.319, 24.063, 24.601, 23.338, 22.349, 21.787, 20.75, 20.444, 19.182, 18.128, 17.048, 15.83, 14.379, 13.238, 11.856, 10.175, 8.987, 8.626, 7.452, 6.509, 5.644, 5.118, 4.796, 4.379, 4.548, 4.005, 3.615, 3.555, 3.321, 3.302, 3.102, 3.102, 3.114, 3.187, 3.123, 3.067, 3.098, 3.474, 3.747, 4.515, 5.548, 6.361, 7.004, 8.448, 14.037, 37.539, 42.197, 39.811, 32.512, 29.053, 23.401, 16.516, 12.775, 9.899, 8.495, 8.165, 7.581, 7.176, 5.66, 4.7, 3.782, 2.883, 2.276, 1.975, 1.688, 1.492, 1.248, 1.131, 0.895, 0.802, 0.609, 0.532, 0.476, 0.456, 0.398, 0.299, 0.31, 0.251, 0.263, 0.216, 0.231, 0.24, 0.277, 0.322, 0.31, 0.251, 0.319, 0.378, 0.395, 0.367, 0.363, 0.339, 0.42, 0.376, 0.4, 0.491, 0.429, 0.342, 0.197, 0.118, 0.068, 0.076, 0.018, 0.002, 0.007, 0.002, 0.008];
const H_LOW = -9400, H_HIGH = 6100, LAND_AT_0 = 0.2762;
const CLIMO = [{"lat": 51.5, "lon": 0.0, "h": 73, "code": "Cfb", "name": "Temperate oceanic", "t": [5.9, 4.8, 5.7, 8.4, 12.1, 15.9, 18.7, 19.8, 18.9, 16.2, 12.5, 8.7], "p": [71, 69, 69, 70, 70, 67, 57, 55, 60, 72, 75, 74]}, {"lat": 23.0, "lon": 10.0, "h": 733, "code": "BWh", "name": "Hot desert", "t": [14.8, 15.1, 17.5, 21.4, 25.8, 29.5, 31.5, 31.3, 28.9, 24.9, 20.5, 16.8], "p": [1, 1, 1, 1, 1, 2, 3, 3, 3, 2, 1, 1]}, {"lat": 0.0, "lon": 20.0, "h": 331, "code": "Af", "name": "Tropical rainforest", "t": [25.8, 25.8, 25.8, 25.8, 25.8, 25.8, 25.8, 25.8, 25.8, 25.8, 25.8, 25.8], "p": [63, 65, 114, 268, 150, 77, 66, 66, 78, 155, 202, 103]}];
const LEGEND_ALL = [{"code": "BWh", "name": "Hot desert", "color": "#FF0000", "share": 0.1258}, {"code": "Aw", "name": "Tropical savanna", "color": "#46AAFA", "share": 0.1245}, {"code": "Dfb", "name": "Warm-summer humid continental", "color": "#37C8FF", "share": 0.1161}, {"code": "ET", "name": "Tundra", "color": "#B2B2B2", "share": 0.115}, {"code": "BSh", "name": "Hot semi-arid", "color": "#F5A500", "share": 0.1064}, {"code": "Dfc", "name": "Subarctic", "color": "#007D7D", "share": 0.0662}, {"code": "Af", "name": "Tropical rainforest", "color": "#0000FF", "share": 0.0633}, {"code": "BSk", "name": "Cold semi-arid", "color": "#FFDC64", "share": 0.0587}, {"code": "BWk", "name": "Cold desert", "color": "#FF9696", "share": 0.0489}, {"code": "Cfa", "name": "Humid subtropical", "color": "#C8FF50", "share": 0.0403}, {"code": "Am", "name": "Tropical monsoon", "color": "#0078FF", "share": 0.0356}, {"code": "Cfb", "name": "Temperate oceanic", "color": "#64FF50", "share": 0.0336}, {"code": "Dfa", "name": "Hot-summer humid continental", "color": "#00FFFF", "share": 0.0335}, {"code": "Cwa", "name": "Monsoon humid subtropical", "color": "#96FF96", "share": 0.0117}, {"code": "Csa", "name": "Hot-summer Mediterranean", "color": "#FFFF00", "share": 0.0057}, {"code": "EF", "name": "Ice cap", "color": "#666666", "share": 0.0056}, {"code": "Csb", "name": "Warm-summer Mediterranean", "color": "#C8C800", "share": 0.0048}, {"code": "Cwb", "name": "Subtropical highland", "color": "#64C864", "share": 0.0028}, {"code": "Dsc", "name": "Dry-summer subarctic", "color": "#963296", "share": 0.0005}];
/*DATA-END*/
const LEGEND = LEGEND_ALL.slice(0, 5);
const PIN = ["#FF6B8B", "#B08CFF", "#FFB547", "#6FE3FF"];

/* ---------- One state for every screen ---------- */
const d1 = (v) => (v > 0 ? "+" : v < 0 ? "−" : "") + Math.abs(v).toFixed(1);
const ST = {
  world: "Earth test",
  base: { quality: "Medium", years: 32, co2: 420, tilt: 23.4, mean: 14.7 },
  preview: { co2: 1200, year: 6, left: "About 20 s", mean: 18.3, target: 18.9, absorbed: 239.6, outgoing: 236.8 },
  after: { mean: 18.9 },                     // the coarse preview at 1,200 ppm, settled
  // The baseline Medium run, being made: 32 years at about 7.5 s a year.
  live: { quality: "Medium", year: 14, left: "About 2 min", absorbed: 239.9, outgoing: 239.3 },
  stale: { tilt: 35 },
  quality: [["Coarse", "about 1 min"], ["Medium", "about 4 min"], ["Fine", "about 13 min"], ["Finest", "Needs more memory", true]],
  greenhouse: { earth: 33, now: 38 },
};
// The change strip after each kind of edit.
const STRIP = {
  co2Live: { short: "CO₂ → 1,200 ppm", setting: "CO₂ 420 → 1,200 ppm", delta: `${d1(ST.preview.mean - ST.base.mean)} °C`, vs: "so far" },
  co2Done: { short: "CO₂ → 1,200 ppm", setting: "CO₂ 420 → 1,200 ppm", delta: `${d1(ST.after.mean - ST.base.mean)} °C`, vs: "vs Medium result" },
  orbit: { short: "Eccentricity → 0.12", setting: "Eccentricity 0.017 → 0.12", delta: "+0.3 °C", vs: "vs Medium result" },
  arid: { short: "Preset Arid", setting: "Preset Arid", delta: "+0.9 °C", vs: "so far" },
  tilt: { short: `Tilt → ${ST.stale.tilt}°`, setting: `Tilt ${ST.base.tilt}° → ${ST.stale.tilt}°`, delta: "", vs: "Medium result kept · previews are off", noShow: true },
};
// Global mean temperature of each year.
const SETTLE = [8.5, 10.3, 11.5, 12.4, 13.0, 13.4, 13.7, 13.9, 14.1, 14.23, 14.33, 14.41, 14.47, 14.52];
const PREVIEW = [14.7, 15.6, 16.4, 17.0, 17.5, 17.9, 18.3];

/* ---------- Ramps ---------- */
const TEMP = [[-40,"38,34,110"],[-28,"45,80,170"],[-16,"85,140,210"],[-7,"160,200,235"],[0,"242,244,240"],[6,"250,234,165"],[13,"250,203,105"],[20,"243,152,62"],[28,"222,88,45"],[34,"180,40,38"],[40,"115,15,30"]];
const TERRAIN = [[-9400,"70,92,126"],[-5500,"92,118,152"],[-3500,"112,140,172"],[-1500,"136,164,194"],[-400,"162,192,218"],[-1,"192,218,234"],[0,"104,158,98"],[700,"188,186,120"],[1300,"196,160,104"],[2200,"166,122,88"],[3200,"150,120,104"],[4300,"196,190,184"],[6100,"238,238,236"]];
const CHANGE = [[-8,"84,39,143"],[-4,"153,142,195"],[0,"247,247,247"],[4,"241,163,64"],[8,"179,88,6"]];
function grad(stops, lo, hi) {
  return "linear-gradient(90deg," + stops.map(([v, c]) => `rgb(${c}) ${((v - lo) / (hi - lo) * 100).toFixed(2)}%`).join(",") + ")";
}
const KOPPEN_STRIP = ["#0000FF","#0078FF","#46AAFA","#FF0000","#FF9696","#F5A500","#FFDC64","#FFFF00","#C8C800","#96FF96","#64C864","#C8FF50","#64FF50","#32C800","#00FFFF","#37C8FF","#007D7D","#00465F","#B2B2B2","#666666"];
const strip = (cs) => "linear-gradient(90deg," + cs.map((c, i) => `${c} ${(i / cs.length * 100).toFixed(1)}% ${((i + 1) / cs.length * 100).toFixed(1)}%`).join(",") + ")";
const RAMP = {
  temp: grad(TEMP, -40, 40), terrain: grad(TERRAIN, -9400, 6100), change: grad(CHANGE, -8, 8), koppen: strip(KOPPEN_STRIP),
  precip: "linear-gradient(90deg,#efe7d6,#bfd8c6,#6fb3c8,#2f73b5,#24357f)",
  snow: "linear-gradient(90deg,#3a4250,#9fb4cc,#ffffff)", arid: "linear-gradient(90deg,#b5793c,#e3c98a,#c9d98f,#4f9a5a)",
  pressure: "linear-gradient(90deg,#2d1e5c,#5b4a9a,#9a8cc8,#e6e0f2)", wind: "linear-gradient(90deg,#20304a,#2f7f8f,#7cc47a,#f1e46a)",
  cloud: "linear-gradient(90deg,#1e2329,#6a737d,#eef1f4)", humid: "linear-gradient(90deg,#c9a46a,#d9d7a0,#6cb6a8,#2a6f8f)",
  sst: grad(TEMP.slice(3), -7, 40), currents: "linear-gradient(90deg,#14243a,#2a6fa0,#7fd4e6)",
  ice: "linear-gradient(90deg,#33404e,#b7c9da,#ffffff)", rivers: "linear-gradient(90deg,#c9d7e6,#5d9bd6,#1d4f9a)",
  veg: "linear-gradient(90deg,#c8b48a,#a7b86a,#4d8f45,#1f5a2e)", hab: "linear-gradient(90deg,#2a2d33,#5a6b4a,#8fbf6a,#d8f08a)",
  truecolor: "linear-gradient(90deg,#1f3f6e,#3d6e9c,#c9b98e,#7f9a5b,#eef0f2)",
};
// The tint of the atmosphere rim for each base layer.
const RIM = { temp: "255,170,110", change: "220,170,230", koppen: "140,190,255", terrain: "120,170,230" };

/* ---------- Icons: stroke paths in a box of 24 (the style of pad/icons.rs) ---------- */
const P = {
  folder: "M3 5h6l2 3h10v11H3z", down: "M6 9l6 6 6-6", right: "M9 6l6 6-6 6", back: "M15 6l-6 6 6 6",
  undo: "M8 5L3 10l5 5M3 10h11c3.04 0 5.5 2.46 5.5 5.5s-2.46 5.5-5.5 5.5h-3",
  redo: "M16 5l5 5-5 5M21 10H10c-3.04 0-5.5 2.46-5.5 5.5s2.46 5.5 5.5 5.5h3",
  panels: "M3 4h18v16H3zM3 9h18M10 9v11", dock: "M3 4h18v16H3zM14 4v16M16.5 8h2M16.5 11h2",
  layers: "M12 4l9 5-9 5-9-5zM3 14l9 5 9-5", close: "M6 6l12 12M18 6L6 18", plus: "M12 5v14M5 12h14", tick: "M5 12l5 5 9-10",
  pin: "M9 3h6l-1 6 3.5 3.5h-11L10 9zM12 12.5V21",
  terrain: "M2 19h20M3.5 19l5.5-9 3.5 5 2.5-3.5 5.5 7.5",
  // A disc with long and short rays.
  star: "M12 8.5a3.5 3.5 0 1 1 0 7 3.5 3.5 0 0 1 0-7zM12 1.5v4M12 18.5v4M1.5 12h4M18.5 12h4M5.6 5.6l1.6 1.6M16.8 16.8l1.6 1.6M5.6 18.4l1.6-1.6M16.8 7.2l1.6-1.6",
  // An ellipse with a planet on it and the star at its center.
  orbit: "M4.3 18.2c-2.2-2.6.4-8 5.6-12s10.6-5.1 12-1.8M19.7 5.8c2.2 2.6-.4 8-5.6 12s-10.6 5.1-12 1.8",
  orbitStar: "M12 10a2 2 0 1 1 0 4 2 2 0 0 1 0-4z",
  // A sphere, its tilted axis, and a turn arrow.
  rotation: "M12 6a6 6 0 1 1 0 12 6 6 0 0 1 0-12zM9.3 2.5l5.4 19M15.5 3.2a9 9 0 0 1 4.6 3.6M20.1 6.8l.3-2.6M20.1 6.8l-2.6-.2",
  // Three stacked wavy lines.
  air: "M3 7c2.5-2 5 2 7.5 0s5-2 7.5 0 2 1 3 0M3 12c2.5-2 5 2 7.5 0s5-2 7.5 0 2 1 3 0M3 17c2.5-2 5 2 7.5 0s5-2 7.5 0 2 1 3 0",
  // A planet and a small moon.
  moons: "M10 6.5a6.5 6.5 0 1 1 0 13 6.5 6.5 0 0 1 0-13zM18.5 3a2.5 2.5 0 1 1 0 5 2.5 2.5 0 0 1 0-5z",
  // A fan of three cards.
  presets: "M8 4.5h8a1 1 0 0 1 1 1V20a1 1 0 0 1-1 1H8a1 1 0 0 1-1-1V5.5a1 1 0 0 1 1-1zM7 7.5L3.6 9a1 1 0 0 0-.5 1.3l3.9 8.8M17 7.5l3.4 1.5a1 1 0 0 1 .5 1.3L17 19.1",
  run: "M3 12h4l3-7 4 14 3-7h4", point: "M12 6a6 6 0 1 1 0 12 6 6 0 0 1 0-12zM12 2v4M12 18v4M2 12h4M18 12h4",
  before: "M12 3.5a8.5 8.5 0 1 1 0 17 8.5 8.5 0 0 1 0-17zM12 3.5v17",
  search: "M10.5 4a6.5 6.5 0 1 1 0 13 6.5 6.5 0 0 1 0-13zM15.5 15.5L20 20", sort: "M4 7h16M7 12h10M10 17h4",
  warnT: "M12 3.5l9.5 16.5h-19zM12 10v4.5M12 17.4v.2", pause: "M9 6.5v11M15 6.5v11", image: "M4 4h16v16H4zM4 16l5-5 4 4 2-2 5 5M15 8.5v.1",
  lat: "M12 3a9 9 0 1 1 0 18 9 9 0 0 1 0-18zM4 9h16M4 15h16", mount: "M2 19l6-10 4 6 3-4 7 8z",
  waves: "M3 9c3-2 6 2 9 0s6-2 9 0M3 15c3-2 6 2 9 0s6-2 9 0", arrow: "M3 12h16M14 7l5 5-5 5",
  mac: "M5 5h14v10H5zM2 19h20",
  grid4: "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z",
  list: "M8 6h12M8 12h12M8 18h12M4 6h.1M4 12h.1M4 18h.1",
  cloud: "M7 18h10.5a4 4 0 0 0 .3-8 6 6 0 0 0-11.6 1.2A3.5 3.5 0 0 0 7 18z",
  snow: "M12 3v18M4.2 7.5l15.6 9M4.2 16.5l15.6-9", up: "M12 19V5M6 11l6-6 6 6", restart: "M4 4v5h5M4.5 9c1.4-3 4.2-5 7.5-5 4.4 0 8 3.6 8 8s-3.6 8-8 8c-3.5 0-6.5-2.2-7.6-5.4",
};
function I(name, cls = "") {
  let extra = "";
  if (name === "more") extra = '<circle class="f" cx="5" cy="12" r="1.6"/><circle class="f" cx="12" cy="12" r="1.6"/><circle class="f" cx="19" cy="12" r="1.6"/>';
  if (name === "orbit") return `<svg class="i ${cls}" viewBox="0 0 24 24"><ellipse cx="12" cy="12" rx="10" ry="5" transform="rotate(-30 12 12)"/><circle cx="12" cy="12" r="2"/><circle class="f" cx="19.8" cy="6.6" r="2.2"/></svg>`;
  if (name === "before") extra = '<path class="f" d="M12 3.5a8.5 8.5 0 0 0 0 17z" opacity=".55"/>';
  if (name === "play") return `<svg class="i ${cls}" viewBox="0 0 24 24"><path class="f" d="M8 5.5v13l10.5-6.5z"/></svg>`;
  return `<svg class="i ${cls}" viewBox="0 0 24 24"><path d="${P[name] || ""}"/>${extra}</svg>`;
}
const fmt = (n, d = 0) => (n < 0 ? "−" : "") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d });

/* ---------- Geometry ---------- */
const RAIL_R = 64, DOCK_L = 854;
const canvasRight = (dock) => (dock ? DOCK_L : 1194);
const canvasCx = (dock) => (RAIL_R + canvasRight(dock)) / 2;
const GY = 440, GD = 620, GI = GD / 0.92;   // the pictures have the sphere at 0.92 of the side, centered on 15° E, 20° N

/* ---------- Chrome builders ---------- */
function statusBar() {
  return `<div class="status"><span>9:41&nbsp;&nbsp;Sat 28 Nov</span><span class="bat">100%<span class="cell"><div></div></span></span></div>`;
}
function worldCard() {
  return `<div class="glass top" style="left:-28px;padding-left:32px"><div class="ib">${I("folder")}</div><div class="vdiv"></div><div class="wname">${ST.world}${I("down")}</div></div>`;
}
function actions({ undo = true, redo = false, dock = true } = {}) {
  return `<div class="glass top" style="right:-28px;padding-right:32px">
    <div class="seg2"><div class="on">Globe</div><div>Flat</div></div><div class="vdiv"></div>
    <div class="ib ${undo ? "" : "off"}">${I("undo")}</div><div class="ib ${redo ? "" : "off"}">${I("redo")}</div><div class="vdiv"></div>
    <div class="ib">${I("panels")}</div><div class="ib ${dock ? "dk" : ""}">${I("dock")}</div></div>`;
}
// The ring motif: progress from 0 to 1, in the accent color.
function ringSvg(p, size = 44, w = 3, color = "#45C4A8") {
  const r = size / 2 - w / 2 - 1, c = 2 * Math.PI * r;
  return `<svg class="r" viewBox="0 0 ${size} ${size}"><circle cx="${size / 2}" cy="${size / 2}" r="${r}" fill="none" stroke="rgba(255,255,255,.18)" stroke-width="${w}"/>
    ${p > 0 ? `<circle cx="${size / 2}" cy="${size / 2}" r="${r}" fill="none" stroke="${color}" stroke-width="${w}" stroke-linecap="round" stroke-dasharray="${(c * p).toFixed(1)} ${c.toFixed(1)}"/>` : ""}</svg>`;
}
function ring(p, inner, size = 44) { return `<div class="ring" style="width:${size}px;height:${size}px">${ringSvg(p, size, size > 30 ? 3 : 2)}${inner}</div>`; }
function capsule(state, cx) {
  const wrap = (inner) => `<div class="glass cap" style="left:${cx ?? 597}px">${inner}</div>`;
  const P_ = ST.preview, L = ST.live;
  switch (state) {
    case "norun": return wrap(`<div class="btn plain" style="padding:0 22px 0 16px">${I("play")}Run climate</div>`);
    case "preview": return wrap(`${ring(P_.year / 18, I("pause", "s18"))}<div class="txt">Preview · year ${P_.year}<span class="t2">${P_.left}</span></div>`);
    case "settling": return wrap(`${ring(L.year / ST.base.years, I("pause", "s18"))}<div class="txt">Year ${L.year}<span class="t2">${L.left}</span></div>`);
    case "stable": return wrap(`<div class="ring" style="color:var(--acc)">${I("tick")}</div><div class="txt">Stable · ${ST.base.years} years</div>`);
    case "ready": return wrap(`<div class="amber"></div><div class="txt" style="padding-right:14px">Preview ready</div><div class="btn pri">Run full result</div>`);
    case "stale": return wrap(`<div class="amber"></div><div class="txt" style="padding-right:14px">Settings changed</div><div class="btn pri">Run again</div>`);
  }
}
// The run state icons, used everywhere: check, ring, pause, amber dot, warning.
function runIcon(kind, size = 16) {
  if (kind === "stable") return `<span style="color:var(--acc);display:flex">${I("tick", size <= 14 ? "s14" : "s16")}</span>`;
  if (kind === "running") return `<span class="ring" style="width:${size}px;height:${size}px">${ringSvg(.45, size, 2)}</span>`;
  if (kind === "paused") return `<span class="sec" style="display:flex">${I("pause", "s14")}</span>`;
  if (kind === "stale") return `<span style="width:8px;height:8px;border-radius:4px;background:var(--warn);margin:0 4px"></span>`;
  if (kind === "failed") return `<span class="warn" style="display:flex">${I("warnT", "s14")}</span>`;
  return "";
}
const SECTIONS = [["terrain", "Terrain"], ["star", "Star"], ["orbit", "Orbit"], ["rotation", "Rotation"], ["air", "Air"], ["moons", "Moons"]];
function rail(open = null, dots = []) {
  const cell = ([k, n]) => `<div class="rc ${open === k ? "on" : ""}">${I(k)}<span>${n}</span>${dots.includes(k) ? '<i class="dot"></i>' : ""}</div>`;
  return `<div class="glass rail">${SECTIONS.map(cell).join("")}<div class="rdiv"></div>${cell(["presets", "Presets"])}</div>`;
}
function sectionCard(icon, title, hint, body) {
  return `<div class="glass scard"><div class="ch">${I(icon)}<span class="tt">${title}</span><div class="ib">${I("close")}</div></div><div class="hint">${hint}</div>${body}</div>`;
}
function slider(name, value, pct, earth, ends) {
  const tick = earth == null ? "" : `<div class="tk ${earth < pct ? "dk" : ""}" style="left:${earth * 100}%"></div>`;
  const tl = earth == null ? "" : `<span style="left:${earth * 100}%;${earth < .12 ? "transform:translateX(-6px)" : ""}">Earth</span>`;
  const a = earth != null && earth < .12 ? "" : `<span style="left:0;transform:none">${ends[0]}</span>`;
  const b = earth != null && earth > .88 ? "" : `<span style="left:auto;right:0;transform:none">${ends[1]}</span>`;
  return `<div class="sld"><div class="hd"><span>${name}</span><span>${value}</span></div>
    <div class="tr"><div class="fl" style="width:${pct * 100}%"></div>${tick}<div class="th" style="left:${pct * 100}%"></div></div><div class="tl">${a}${tl}${b}</div></div>`;
}
function sliderCompact(name, value, pct, earth, ends) {
  return `<div class="sld cmp">${slider(name, value, pct, earth, ends).replace('<div class="sld">', "").replace(/<\/div>$/, "")}</div>`;
}
function seg(items, on, style = "") { return `<div class="seg" style="${style}">${items.map((t) => `<div class="${t === on ? "on" : ""}">${t}</div>`).join("")}</div>`; }
function stepper(v, w = 84) { return `<div class="step"><span>−</span><b style="min-width:${w}px">${v}</b><span>+</span></div>`; }

// Layer card at the top right of the canvas.
// Layer card at the top right of the canvas. `o.x` and `o.w` override the iPad place.
function layerCard(o) {
  const w = o.w ?? 320, x = o.x ?? canvasRight(o.dock !== false) - 12 - w;
  let body = "", right = "";
  if (o.classes && o.expanded) {
    body = o.classes.map((c) => `<div class="row" style="min-height:40px"><span class="swatch" style="background:${c.color}"></span><span style="width:34px;font-weight:500">${c.code}</span><span class="n sec" style="line-height:18px">${c.name}</span><span class="v">${Math.round(c.share * 100)} %</span></div>`).join("") +
      `<div class="row"><span class="n">All classes</span><span class="chev">${I("right", "s16")}</span></div>`;
  } else if (o.classes) {
    right = `<span class="sec" style="margin-left:auto;display:flex;align-items:center;gap:2px;font-size:14px">${o.classes.length} classes${I("right", "s14")}</span>`;
    body = `<div class="swrow">${o.classes.map((c) => `<span><i style="background:${c.color}"></i>${c.code}</span>`).join("")}</div>`;
  } else {
    const [lo, hi] = o.domain, pos = (v) => ((v - lo) / (hi - lo) * 100).toFixed(2);
    body = `<div class="ramp ${o.stale ? "stale" : ""}" style="background:${o.ramp}">${o.probe != null ? `<div class="probe" style="left:${pos(o.probe)}%"></div>` : ""}</div>
      <div class="ticks">${o.ticks.map((t) => `<i style="left:${pos(t)}%"></i><span style="left:${pos(t)}%">${o.plus && t > 0 ? "+" : ""}${fmt(t)}</span>`).join("")}<span style="left:auto;right:0;transform:none">${o.unit}</span></div>`;
  }
  if (o.strip) body += changeStrip(o.strip, o.showLabel);
  return `<div class="glass lcard" style="left:${x}px;width:${w}px;${o.style || ""}"><div class="nm"><span>${o.name}${o.month ? ` <span class="sec">· ${o.month}</span>` : ""}</span>${I("down")}${right}</div>${body}</div>`;
}
// The change strip: the setting, the global change, Show change, and Undo. It stays until the next edit.
function changeStrip(s, showLabel = "Show change") {
  return `<div class="strip"><div class="s1">${s.setting}${s.delta ? ` · <b>${s.delta}</b> <span class="sec">${s.vs || ""}</span>` : `<br><span class="sec">${s.vs || ""}</span>`}</div>
    <div class="s2">${s.noShow ? "" : `<div class="btn text md">${showLabel}</div>`}<div class="btn text md">Undo</div></div></div>`;
}
const MON = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const MONTH = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
// Month bar, centered in the canvas. `m` is 0 to 11, or 12 for Year.
function monthBar(dock, m = 6, before = false) {
  return `<div class="glass mbar" style="left:${canvasCx(dock)}px"><div class="ib">${I("play", "s18")}</div><div style="width:4px"></div>
    ${MON.map((n, i) => `<div class="mc ${i === m ? "on" : ""}">${n}</div>`).join("")}
    <div class="vdiv" style="margin:0 8px"></div><div class="mc y ${m === 12 ? "on" : ""}">Year</div>
    <div class="vdiv" style="margin:0 4px"></div><div class="bef ${before ? "on" : ""}">${I("before", "s18")}Before</div></div>`;
}
// A globe view is { cx, cy, d }; `true` and `false` stand for the iPad canvas with and without the dock.
function V(v) { return typeof v === "object" ? v : { cx: canvasCx(v), cy: GY, d: GD }; }
function globe(src, v, o = {}) {
  const g = V(v), gi = g.d / 0.92, rim = RIM[o.rim || "temp"];
  return `<div class="rim" style="left:${g.cx - g.d / 2}px;top:${g.cy - g.d / 2}px;width:${g.d}px;height:${g.d}px;box-shadow:0 0 ${g.d * .055}px ${g.d * .01}px rgba(${rim},.16)"></div>
    <img class="globe ${o.dim ? "dim" : ""}" src="assets/${src}.png" style="left:${g.cx - gi / 2}px;top:${g.cy - gi / 2}px;width:${gi}px;height:${gi}px;${o.style || ""}">`;
}
function project(lat, lon, v) {
  const g = V(v), r = Math.PI / 180, p0 = 20 * r, dl = (lon - 15) * r, f = lat * r;
  const x = Math.cos(f) * Math.sin(dl), y = Math.cos(p0) * Math.sin(f) - Math.sin(p0) * Math.cos(f) * Math.cos(dl);
  const vis = Math.sin(p0) * Math.sin(f) + Math.cos(p0) * Math.cos(f) * Math.cos(dl);
  return [g.cx + x * g.d / 2, g.cy - y * g.d / 2, vis];
}
// A pin: the color of its line in the climograph. The probe is a ring with a center dot.
function pin(k, v, color = PIN[0], scale = 1) {
  const [x, y] = project(CLIMO[k].lat, CLIMO[k].lon, v);
  return `<svg class="pin" style="left:${x}px;top:${y}px;width:${26 * scale}px;height:${34 * scale}px;margin:${-33 * scale}px 0 0 ${-13 * scale}px" viewBox="0 0 26 34"><path d="M13 33C13 33 2 20.5 2 12.5a11 11 0 0 1 22 0C24 20.5 13 33 13 33z" fill="${color}" stroke="#14171A" stroke-width="1.5"/><circle cx="13" cy="12.5" r="4.2" fill="#fff"/></svg>`;
}
function probe(k, v, scale = 1) {
  const [x, y] = project(CLIMO[k].lat, CLIMO[k].lon, v), s = 26 * scale;
  return `<svg class="pin" style="left:${x}px;top:${y}px;width:${s}px;height:${s}px;margin:${-s / 2}px 0 0 ${-s / 2}px" viewBox="0 0 26 26"><circle cx="13" cy="13" r="10" fill="rgba(20,23,26,.35)" stroke="#fff" stroke-width="2.5"/><circle cx="13" cy="13" r="10" fill="none" stroke="#14171A" stroke-width="1" opacity=".6" transform="scale(1.13) translate(-1.5 -1.5)"/><circle cx="13" cy="13" r="2.6" fill="#fff"/></svg>`;
}
// An orthographic graticule every 30°.
// An orthographic graticule every 30°.
function graticule(v) {
  let d = "";
  const line = (pts) => { let s = "", on = false; for (const [lat, lon] of pts) { const [x, y, vis] = project(lat, lon, v); if (vis > 0) { s += (on ? "L" : "M") + x.toFixed(1) + "," + y.toFixed(1); on = true; } else on = false; } return s; };
  for (let lat = -60; lat <= 60; lat += 30) { const p = []; for (let lon = -180; lon <= 180; lon += 3) p.push([lat, lon]); d += line(p); }
  for (let lon = -180; lon < 180; lon += 30) { const p = []; for (let lat = -90; lat <= 90; lat += 3) p.push([lat, lon]); d += line(p); }
  return `<svg class="overlay"><path d="${d}" fill="none" stroke="rgba(255,255,255,.38)" stroke-width="1"/></svg>`;
}
// Subtle diagonal hatching over the globe, for a result that is out of date.
// A before/after wipe at x: the left of the line shows `before`, the right shows `after`.
function wipe(before, after, v, x, labels) {
  const g = V(v), gi = g.d / 0.92, left = g.cx - gi / 2, top = g.cy - gi / 2;
  return globe(before, v) + `<img class="globe" src="assets/${after}.png" style="left:${left}px;top:${top}px;width:${gi}px;height:${gi}px;clip-path:inset(0 0 0 ${x - left}px)">
    <svg class="overlay" style="z-index:4"><line x1="${x}" x2="${x}" y1="${g.cy - g.d / 2 - 12}" y2="${g.cy + g.d / 2 + 4}" stroke="#fff" stroke-width="2"/></svg>
    <div class="abs" style="left:${x - 22}px;top:${g.cy - 22}px;width:44px;height:44px;border-radius:22px;background:#fff;z-index:5;display:flex;align-items:center;justify-content:center;color:#14171A;box-shadow:0 2px 8px rgba(0,0,0,.4)">
      <svg class="i s16" viewBox="0 0 24 24"><path d="M9 6l-6 6 6 6M15 6l6 6-6 6"/></svg></div>
    <div class="glass pill" style="left:${x - 12}px;top:${labels.y}px;transform:translateX(-100%)">${labels.before}</div><div class="glass pill" style="left:${x + 12}px;top:${labels.y}px;transform:none">${labels.after}</div>`;
}
function toast(cx, text, action) {
  return `<div class="glass toast" style="left:${cx}px;top:690px">${text}${action ? `<div class="btn text md" style="margin-left:4px">${action}</div>` : '<span style="width:16px"></span>'}</div>`;
}

/* ---------- Dock and panes (order: Layers, Point, Run) ---------- */
function dock(panes, o = {}) {
  return `<div class="glass dock" style="${o.height ? `height:${o.height}px;` : ""}">${panes.join('<div class="hdiv" style="margin:0"></div>')}</div>
    <div class="handle" style="top:${92 + (o.handle ?? 140)}px"><div></div></div>`;
}
function paneHead(icon, title, open, sum = "") {
  return `<div class="ph">${I(icon)}<span class="tt">${title}</span><span class="sum">${sum}</span><div class="ib">${I(open ? "down" : "right", "s18")}</div></div>`;
}
const folded = (icon, title, sum = "") => paneHead(icon, title, false, sum);
const LAYER_GROUPS = [
  ["Climate", [["Temperature", "temp"], ["Precipitation", "precip"], ["Snow", "snow"], ["Aridity", "arid"], ["Climate class", "koppen"], ["Change from before", "change"]]],
  ["Atmosphere", [["Pressure", "pressure"], ["Wind", "wind"], ["Cloud", "cloud"], ["Humidity", "humid"]]],
  ["Oceans", [["Sea surface temperature", "sst"], ["Currents", "currents"]]],
  ["Surface", [["Terrain", "terrain"], ["Ice and snow", "ice"], ["Rivers", "rivers"]]],
  ["Life", [["Vegetation", "veg"], ["Habitability", "hab"]]],
  ["Satellite", [["True color", "truecolor"]]],
];
const OVERLAYS = [["Contours", false], ["Wind", false], ["Currents", false], ["Rivers", false], ["Coastline", false], ["Graticule", true]];
function layerRows(group, sel) {
  return LAYER_GROUPS.find((g) => g[0] === group)[1].map(([n, r]) => `<div class="row ${n === sel ? "sel" : ""}"><span class="n">${n}</span><span class="rp" style="background:${RAMP[r]}"></span><span style="width:18px;display:flex;color:var(--acc)">${n === sel ? I("tick", "s18") : ""}</span></div>`).join("");
}
function groupChips(on, w = 340) {
  return `<div class="chips">${LAYER_GROUPS.map(([g]) => `<div class="gchip ${g === on ? "on" : ""}">${g}</div>`).join("")}</div>`;
}
function layersPane(sel, overlays = true) {
  let h = paneHead("layers", "Layers", true) + groupChips("Climate") + layerRows("Climate", sel);
  if (overlays) h += `<div class="hdiv" style="margin:8px 16px 0"></div><div class="lbl" style="padding-top:10px">Overlays</div>` +
    OVERLAYS.map(([n, on]) => `<div class="row"><span class="n">${n}</span><span class="sw ${on ? "" : "no"}"></span></div>`).join("") + '<div style="height:8px"></div>';
  else h += '<div style="height:8px"></div>';
  return h;
}

/* ---------- Charts ---------- */
const AX = 'fill="rgba(216,220,226,.8)" font-size="11"';
function convergence(o) {
  const W = o.w || 308, H = o.h || 120, L = 34, R = 8, T = 16, B = 26;
  const X = (y) => L + (y / o.xmax) * (W - L - R), Y = (t) => T + (1 - (t - o.ymin) / (o.ymax - o.ymin)) * (H - T - B);
  let s = `<svg width="${W}" height="${H}" style="display:block;margin:0 16px" font-family="UI" font-weight="300">`;
  for (let t = o.ymin; t <= o.ymax + 1e-6; t += o.ystep) s += `<line x1="${L}" x2="${W - R}" y1="${Y(t)}" y2="${Y(t)}" stroke="rgba(255,255,255,.07)"/><text x="${L - 6}" y="${Y(t) + 4}" text-anchor="end" ${AX}>${t}</text>`;
  s += `<text x="${L - 6}" y="${T - 6}" text-anchor="end" ${AX}>°C</text>`;
  for (let y = 0; y <= o.xmax; y += o.xstep) s += `<text x="${X(y)}" y="${H - 12}" text-anchor="middle" ${AX}>${y}</text>`;
  s += `<text x="${W - R}" y="${H - 1}" text-anchor="end" ${AX}>Years</text>`;
  if (o.before != null) s += `<line x1="${L}" x2="${W - R}" y1="${Y(o.before)}" y2="${Y(o.before)}" stroke="rgba(216,220,226,.5)" stroke-dasharray="3 3"/><text x="${W - R}" y="${Y(o.before) - 5}" text-anchor="end" ${AX}>Before ${o.before.toFixed(1)} °C</text>`;
  if (o.band != null) s += `<rect x="${L}" width="${W - L - R}" y="${Y(o.band + o.bandH)}" height="${Y(o.band - o.bandH) - Y(o.band + o.bandH)}" fill="rgba(216,220,226,.12)"/><text x="${W - R}" y="${Y(o.band + o.bandH) - 5}" text-anchor="end" ${AX}>Stable band</text>`;
  const pts = o.data.map((t, i) => [X(i + (o.x0 ?? 0)), Y(t)]), last = pts[pts.length - 1];
  if (o.proj) s += `<path d="M${last.join(",")} ${o.proj.map(([y, t]) => `L${X(y)},${Y(t)}`).join(" ")}" fill="none" stroke="rgba(231,233,236,.5)" stroke-width="1.5" stroke-dasharray="2 4" stroke-linecap="round"/>`;
  s += `<path d="M${pts.map((p) => p.join(",")).join(" L")}" fill="none" stroke="#E7E9EC" stroke-width="2" stroke-linejoin="round"/>`;
  s += pts.map((p) => `<circle cx="${p[0]}" cy="${p[1]}" r="1.8" fill="#E7E9EC"/>`).join("");
  s += `<circle cx="${last[0]}" cy="${last[1]}" r="4.5" fill="#E7E9EC" stroke="#2a2c2f" stroke-width="2"/>`;
  return s + "</svg>";
}
// Climograph: temperature lines for each pin, precipitation bars for the focused pin, one zero baseline.
// Climograph: one temperature line for each row, precipitation bars for the focused row, one zero line.
// rows: [{ pt, color, label }]
function climograph(rows, focus = 0, m = 6, W = 308) {
  const H = 172, L = 30, R = 34, T = 26, B = 34, cw = (W - L - R) / 12;
  const all = rows.flatMap((r) => r.pt.t);
  const tmin = Math.min(-10, Math.floor(Math.min(...all) / 10) * 10), tmax = Math.max(30, Math.ceil(Math.max(...all) / 10) * 10);
  const Y = (t) => T + (1 - (t - tmin) / (tmax - tmin)) * (H - T - B), YP = (p) => Y(p / 3);   // 10 °C on the left = 30 mm on the right
  let s = `<svg width="${W}" height="${H}" style="display:block;margin:0 16px" font-family="UI" font-weight="300">`;
  s += `<rect x="${L + m * cw}" y="${T - 4}" width="${cw}" height="${H - T - B + 4}" rx="4" fill="rgba(255,255,255,.1)"/>`;
  for (let t = tmin; t <= tmax; t += 10) s += `<line x1="${L}" x2="${W - R}" y1="${Y(t)}" y2="${Y(t)}" stroke="rgba(255,255,255,${t === 0 ? .32 : .07})"/><text x="${L - 6}" y="${Y(t) + 4}" text-anchor="end" ${AX}>${fmt(t)}</text>`;
  for (let t = 0; t <= tmax; t += 10) s += `<text x="${W - R + 6}" y="${Y(t) + 4}" ${AX}>${t * 3}</text>`;
  s += `<text x="${L - 6}" y="${T - 7}" text-anchor="end" ${AX}>°C</text><text x="${W - R + 6}" y="${T - 7}" ${AX}>mm</text>`;
  rows[focus].pt.p.forEach((p, i) => { s += `<rect x="${L + i * cw + 4}" y="${YP(p)}" width="${cw - 8}" height="${Math.max(1, Y(0) - YP(p))}" rx="2" fill="rgba(110,160,225,.6)"/>`; });
  MON.forEach((l, i) => { s += `<text x="${L + (i + .5) * cw}" y="${H - 21}" text-anchor="middle" ${AX}>${l[0]}</text>`; });
  rows.forEach((r, k) => {
    s += `<path d="M${r.pt.t.map((t, i) => `${L + (i + .5) * cw},${Y(t)}`).join(" L")}" fill="none" stroke="${r.color}" stroke-width="${k === focus ? 2.4 : 1.8}" stroke-linejoin="round"/>`;
    s += `<circle cx="${L + (m + .5) * cw}" cy="${Y(r.pt.t[m])}" r="4" fill="${r.color}" stroke="#2a2c2f" stroke-width="1.5"/>`;
  });
  s += `<rect x="${L}" y="${H - 11}" width="10" height="8" rx="1.5" fill="rgba(110,160,225,.6)"/><text x="${L + 15}" y="${H - 3}" ${AX}>Bars: precipitation at ${rows[focus].label}</text>`;
  return s + "</svg>";
}
function histo(w, h) {
  const n = HYPSO.length, bw = w / n, max = Math.sqrt(Math.max(...HYPSO)), hx = (0 - H_LOW) / (H_HIGH - H_LOW) * w;
  let s = `<svg width="${w}" height="${h}" style="display:block;overflow:visible"><rect width="${w}" height="${h}" rx="14" fill="rgba(0,0,0,.34)"/>`;
  HYPSO.forEach((a, i) => { const bh = Math.max(1, Math.sqrt(a) / max * (h - 16)); s += `<rect x="${(i * bw).toFixed(2)}" y="${(h - 6 - bh).toFixed(2)}" width="${(bw + .3).toFixed(2)}" height="${bh.toFixed(2)}" fill="${H_LOW + i * 100 < 0 ? "rgba(122,166,214,.9)" : "rgba(204,178,122,.95)"}"/>`; });
  return s + `<line x1="${hx}" x2="${hx}" y1="-4" y2="${h + 4}" stroke="#fff" stroke-width="2"/><rect x="${hx - 6}" y="${h / 2 - 14}" width="12" height="28" rx="6" fill="#fff" stroke="rgba(0,0,0,.35)"/></svg>`;
}
function histoBlock(w, h = 88) {
  const hx = (0 - H_LOW) / (H_HIGH - H_LOW) * w;
  return `<div style="padding:0 16px">${histo(w, h)}
    <div style="position:relative;height:18px;font-size:11px" class="sec"><span style="position:absolute;left:0;top:5px">${fmt(H_LOW)}</span>
      <span style="position:absolute;left:${hx}px;top:5px;transform:translateX(-50%)">0</span><span style="position:absolute;right:0;top:5px">${fmt(H_HIGH)} m</span></div>
    <div style="display:flex;align-items:center;justify-content:space-between;height:48px;margin-top:2px">
      <span style="line-height:18px">Sea level<br><span class="sec" style="font-size:13px">${Math.round(LAND_AT_0 * 100)} % land</span></span>${stepper("0 m")}</div></div>`;
}

/* ---------- Section card bodies ---------- */
const logPos = (v, lo, hi) => (Math.log10(v) - Math.log10(lo)) / (Math.log10(hi) - Math.log10(lo));
function airBody(co2, opts = {}) {
  const sl = opts.compact ? sliderCompact : slider;
  return `<div class="lbl" style="padding-top:2px">Humidity</div>${seg(["Drier", "Earth-like", "Wetter"], "Earth-like")}
    <div class="hint" style="padding:8px 16px 4px;font-size:13px">Less water vapor gives less rain and colder nights.</div>` +
    sl("Surface pressure", "1.00 bar", logPos(1, .1, 10), logPos(1, .1, 10), ["0.1", "10 bar"]) +
    sl("CO₂", fmt(co2) + " ppm", logPos(co2, 10, 100000), logPos(420, 10, 100000), ["10", "100,000 ppm"]) +
    sl("CH₄", "1.9 ppm", logPos(1.9, .1, 1000), logPos(1.9, .1, 1000), ["0.1", "1,000 ppm"]) +
    `<div class="row" style="margin-top:4px"><span class="n">Greenhouse warming</span><span>+${co2 === 420 ? ST.greenhouse.earth : ST.greenhouse.now} °C</span><span class="sec" style="font-size:13px">Earth +${ST.greenhouse.earth} °C</span></div>`;
}
function orbitFigure(month) {
  const W = 288, H = 200, cx = 136, cy = 100, k = 50, a = k, e = 0.12, b = a * Math.sqrt(1 - e * e), c = a * e;
  const hzIn = .75 * k, hzOut = 1.77 * k, ex = cx + c;
  // Closest approach in January; the planet moves counterclockwise, one twelfth of the mean anomaly a month (true anomaly from Kepler's equation).
  const M = (month / 12) * 2 * Math.PI; let E = M; for (let i = 0; i < 8; i++) E = M + e * Math.sin(E);
  const px = ex - a * Math.cos(E), py = cy + b * Math.sin(E);
  return `<svg width="${W}" height="${H}" style="display:block;margin:0 16px" font-family="UI" font-weight="300" font-size="11">
  <defs><radialGradient id="sg"><stop offset="0" stop-color="#fff6d8"/><stop offset=".45" stop-color="#ffe7a3"/><stop offset="1" stop-color="#ffd66b" stop-opacity="0"/></radialGradient></defs>
  <rect width="${W}" height="${H}" rx="16" fill="rgba(0,0,0,.3)"/>
  <circle cx="${cx}" cy="${cy}" r="${(hzIn + hzOut) / 2}" fill="none" stroke="rgba(205,235,135,.16)" stroke-width="${hzOut - hzIn}"/>
  <circle cx="${cx}" cy="${cy}" r="${hzIn}" fill="none" stroke="rgba(205,235,135,.5)"/><circle cx="${cx}" cy="${cy}" r="${hzOut}" fill="none" stroke="rgba(205,235,135,.5)"/>
  <circle cx="${cx}" cy="${cy}" r="${k}" fill="none" stroke="rgba(255,255,255,.3)" stroke-dasharray="2 4"/>
  <text x="${W - 12}" y="22" fill="rgba(215,240,150,.95)" text-anchor="end">Habitable zone</text>
  <ellipse cx="${ex}" cy="${cy}" rx="${a}" ry="${b}" fill="none" stroke="#E7E9EC" stroke-width="1.8"/>
  <circle cx="${cx}" cy="${cy}" r="16" fill="url(#sg)"/><circle cx="${cx}" cy="${cy}" r="6.5" fill="#fff4cf"/>
  ${month === 0 ? "" : `<text x="${ex - a - 12}" y="${cy + 4}" fill="#E7E9EC" text-anchor="end">Closest</text>`}
  <circle cx="${px}" cy="${py}" r="16" fill="rgba(255,255,255,.1)" stroke="rgba(255,255,255,.4)" stroke-dasharray="2 3"/>
  <circle cx="${px}" cy="${py}" r="6.5" fill="#5f8fd0" stroke="#fff" stroke-width="1.5"/>
  ${month === 0 ? `<text x="${px - 22}" y="${py + 4}" fill="#E7E9EC" text-anchor="end">Jan · closest</text>` : `<text x="${px}" y="${py - 22}" fill="#E7E9EC" text-anchor="middle">${MON[month]}</text>`}
  <text x="${W - 12}" y="${H - 12}" ${AX} text-anchor="end">Dashed: Earth</text></svg>`;
}
const PRESETS = [["Earth-like", "Today's Earth", "earth"], ["Arid", "Less water, thinner air", "arid"], ["Humid", "More water vapor", "humid"],
  ["Cold", "Weaker sunlight", "cold"], ["Hot house", "Much more CO₂", "hothouse"], ["Tidally locked", "One side faces the star", "locked"]];
// The facts of the Arid preset, as differences from Earth.
function presetFacts() {
  return `<div style="padding:0 16px 4px">${[["air", "Pressure 0.6 bar"], ["waves", "Humidity: drier"], ["cloud", "Clouds −30 %"]].map(([i, t]) =>
    `<div style="display:flex;align-items:center;gap:10px;height:28px;font-size:14px"><span class="sec" style="display:flex">${I(i, "s16")}</span>${t}</div>`).join("")}
    <div class="sec" style="font-size:13px;margin-top:4px">In the habitable zone</div></div>`;
}
/* ---------- Dock pane bodies ---------- */
function energy(a, o, status) {
  return `<div class="lbl" style="display:flex;justify-content:space-between;padding-top:10px"><span>Energy balance</span><span style="color:var(--text);display:flex;align-items:center;gap:4px">${I("up", "s14")}${status}</span></div>
    <div class="row" style="min-height:34px"><span class="n">Absorbed sunlight</span><span class="v">${a.toFixed(1)} W/m²</span></div>
    <div class="row" style="min-height:34px"><span class="n">Outgoing heat</span><span class="v">${o.toFixed(1)} W/m²</span></div>`;
}
const RECENT = [["preset-earth", "Earth-like", ST.base.mean, "Medium"], ["preset-cold", `Tilt ${ST.stale.tilt}°`, 14.3, "Coarse"], ["preset-arid", "Arid", 16.2, "Coarse"], ["preset-hothouse", "CO₂ 600 ppm", 16.6, "Coarse"]];
function recent(n = 4) {
  return `<div class="lbl" style="padding-top:12px">Recent results</div>` + RECENT.slice(0, n).map(([img, chip, mean, q]) =>
    `<div class="row" style="gap:10px"><img src="assets/${img}.png" style="width:30px;height:30px;border-radius:15px"><span class="n"><span class="fact" style="height:26px;font-size:13px">${chip}</span></span><span class="v">${mean.toFixed(1)} °C · ${q}</span>${runIcon("stable", 14)}</div>`).join("") + '<div style="height:8px"></div>';
}
function runPreview() {
  const p = ST.preview;
  return paneHead("run", "Run", true) +
    `<div style="padding:0 16px 6px"><div class="big">Preview · year ${p.year}</div><div class="sec" style="font-size:14px;margin-top:2px">${p.left} left · Preview from last state · Coarse</div></div>
    <div class="lbl" style="padding-top:6px">Global mean temperature</div>
    ${convergence({ data: PREVIEW, xmax: 18, xstep: 3, ymin: 14, ymax: 20, ystep: 2, before: ST.base.mean, proj: [[9, 18.6], [12, 18.78], [16, p.target]], h: 128 })}
    ${energy(p.absorbed, p.outgoing, "Warming")}${recent(4)}`;
}
function runSettling() {
  const L = ST.live;
  return paneHead("run", "Run", true) +
    `<div style="padding:0 16px 4px;display:flex;align-items:center;gap:12px"><div style="flex:1"><div class="big">Year ${L.year}</div><div class="sec" style="font-size:14px;margin-top:2px">${L.left} left · ${L.quality}</div></div>
      <div class="btn plain" style="padding:0 16px 0 12px">${I("pause", "s18")}Pause</div></div>
    <div class="lbl" style="padding-top:8px">Quality · time to stable</div>
    ${ST.quality.map(([n, t, off]) => `<div class="row ${n === L.quality ? "sel" : ""}" style="${off ? "opacity:.45" : ""}"><span class="n">${n}</span><span class="v">${t}</span><span style="width:18px;display:flex;color:var(--acc)">${n === L.quality ? I("tick", "s18") : ""}</span></div>`).join("")}
    <div class="hint" style="padding:4px 16px 2px;font-size:13px">A new quality starts a full run.</div>
    <div class="row"><span class="n">Update while editing</span><span class="sw"></span></div>
    <div class="row"><span class="n">Stop when stable</span><span class="sw"></span></div>
    <div class="lbl" style="padding-top:6px">Global mean temperature</div>
    ${convergence({ data: SETTLE, x0: 1, xmax: 32, xstep: 8, ymin: 8, ymax: 16, ystep: 2, band: ST.base.mean, bandH: .45, proj: [[20, 14.62], [26, 14.67], [32, ST.base.mean]], h: 96 })}
    ${energy(L.absorbed, L.outgoing, "Warming, slowing")}
    <div style="display:flex;align-items:center;gap:6px;padding:2px 8px 8px"><div class="btn text" style="padding:0 8px;height:40px">${I("restart", "s16")}Restart</div><span class="sec" style="font-size:13px">Discards this run</span></div>`;
}
// The Point panel: the probe and the pins. `focus` is the row that shows its bars.
function pointPane(focus = 0, W = 308) {
  const rows = [{ pt: CLIMO[0], color: "#E7E9EC", label: "the probe", probe: true }, { pt: CLIMO[1], color: PIN[0], label: "pin 1" }];
  const a = rows[focus].pt;
  const why = [["lat", `Mid-latitudes, ${a.lat.toFixed(1)}° N`, "clear seasons"], ["mount", `Low land, ${a.h} m`, "no cooling from height"], ["waves", "Near the sea, 40 km", "mild winters"], ["arrow", "Wind from the sea, from the west", "wet all year"], ["snow", "No sea ice nearby", ""]];
  return paneHead("point", "Point", true) +
    `<div style="padding:0 16px 6px"><div>${a.lat.toFixed(1)}° N, ${a.lon.toFixed(1)}° E</div><div class="sec" style="font-size:13px;margin-top:2px">${a.h} m · Land · <b style="color:var(--text);font-weight:500">${a.code}</b> ${a.name}</div></div>
    ${climograph(rows, focus, 6, W)}<div style="height:2px"></div>
    ${rows.map((r, k) => `<div class="row ${k === focus ? "sel" : ""}" style="gap:10px;padding-right:${r.probe ? 8 : 0}px">${r.probe ? `<span style="display:flex;color:var(--text)">${I("point", "s16")}</span>` : `<span style="width:12px;height:12px;border-radius:6px;background:${r.color};flex:none;margin:0 2px"></span>`}<span class="n" style="line-height:18px"><span>${r.probe ? "Probe" : "Pin 1"} · ${r.pt.code} ${r.pt.lat.toFixed(1)}° N</span><br><span class="sec" style="font-size:13px">July ${r.pt.t[6].toFixed(1)} °C · ${r.pt.p[6]} mm</span></span>${r.probe ? "" : `<div class="ib" style="color:var(--sec)">${I("close", "s16")}</div>`}</div>`).join("")}
    <div class="lbl" style="padding-top:10px">Why this climate</div>
    ${why.map(([i, t, e]) => `<div class="row" style="min-height:30px;gap:10px;align-items:flex-start;padding-top:5px;padding-bottom:5px"><span class="sec" style="display:flex;margin-top:1px">${I(i, "s16")}</span><span class="n" style="font-size:14px;line-height:19px">${t}${e ? ` <span class="sec">→ ${e}</span>` : ""}</span></div>`).join("")}
    <div style="padding:8px 16px 12px"><div class="btn plain" style="width:100%">${I("pin", "s18")}Pin place</div></div>`;
}

/* ---------- Worlds of the start screen ---------- */
// [name, picture, run state, status text, place and date]
const WORLDS = [
  [ST.world, "preset-earth", "stable", `Stable · ${ST.base.years} years`, "On this iPad", "2026-11-28"],
  ["Kareth", "world-kareth", "stable", "Stable · 41 years", "iCloud Drive", "2026-11-26"],
  ["Thalassa", "world-thalassa", "paused", "Run paused · year 14", "On this iPad", "2026-11-24"],
  ["Dune", "world-dune", "stable", "Stable · 27 years", "iCloud Drive", "2026-11-22"],
  ["Umbra", "world-umbra", "stale", "Settings changed", "iCloud Drive", "2026-11-19"],
  ["Sorrel", "world-new", "none", "No run", "On this iPad", "2026-11-12"],
];
const worldStatus = (st, text) => `${runIcon(st, 14)}<span class="${st === "stale" ? "warn" : st === "none" ? "sec" : ""}">${text}</span>`;
