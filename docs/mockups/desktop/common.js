/* Icons: stroke paths in a box of 24. */
const P = {
  globe: "M12 3a9 9 0 1 1 0 18 9 9 0 0 1 0-18zM3 12h18M12 3c2.6 2.5 3.8 5.5 3.8 9s-1.2 6.5-3.8 9M12 3c-2.6 2.5-3.8 5.5-3.8 9s1.2 6.5 3.8 9",
  flat: "M3 5h18v14H3zM3 12h18M9 5v14M15 5v14",
  atlas: "M12 6c-2-1.5-5-2-9-2v14c4 0 7 .5 9 2 2-1.5 5-2 9-2V4c-4 0-7 .5-9 2zM12 6v14",
  sideL: "M3 4h18v16H3zM9 4v16M5 8h2M5 11h2",
  sideR: "M3 4h18v16H3zM15 4v16M17 8h2M17 11h2",
  bottom: "M3 4h18v16H3zM3 14h18",
  undo: "M8 5L3 10l5 5M3 10h11a5.5 5.5 0 0 1 0 11h-3",
  redo: "M16 5l5 5-5 5M21 10H10a5.5 5.5 0 0 0 0 11h3",
  pan: "M8 13V5.5a1.5 1.5 0 0 1 3 0V12M11 11V4a1.5 1.5 0 0 1 3 0v7M14 11V5.5a1.5 1.5 0 0 1 3 0V13M17 9.5a1.5 1.5 0 0 1 3 0V15a7 7 0 0 1-7 7h-1a7 7 0 0 1-5.6-2.8L3.6 15.4a1.6 1.6 0 0 1 2.5-2L8 15.5",
  sculpt: "M4 20c3 0 5-1.5 5-4a2.5 2.5 0 0 0-5 0c0 1.5-1 3-1 4zM9.5 14.5L20 4M13 12l2 2",
  terrain: "M2 19h20M3.5 19l5.5-9 3.5 5 2.5-3.5 5.5 7.5",
  line: "M4 18c3-7 5-9 8-7s5 0 8-6",
  polygon: "M5 7l7-3 7 4-1.5 9-8.5 3-5-6z",
  polybrush: "M5 7l7-3 7 4-1.5 9-8.5 3-5-6zM9 12a3 3 0 1 0 6 0 3 3 0 0 0-6 0",
  point: "M12 21s-6-6.1-6-11a6 6 0 0 1 12 0c0 4.9-6 11-6 11zM12 8a2 2 0 1 1 0 4 2 2 0 0 1 0-4z",
  select: "M5 3l13 9-6 1.5L9 20z",
  vertex: "M4 18L12 6l8 12M2.5 16.5h3v3h-3zM10.5 4.5h3v3h-3zM18.5 16.5h3v3h-3z",
  split: "M6 6a2.5 2.5 0 1 1 0 .1M6 18a2.5 2.5 0 1 1 0-.1M8 8l12 10M8 16L20 6",
  measure: "M3 16L16 3l5 5L8 21zM7 12l2 2M10 9l2 2M13 6l2 2",
  snap: "M6 3v8a6 6 0 0 0 12 0V3h-4v8a2 2 0 0 1-4 0V3zM6 7h4M14 7h4",
  eye: "M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12zM12 9a3 3 0 1 1 0 6 3 3 0 0 1 0-6z",
  eyeOff: "M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12zM4 4l16 16",
  plus: "M12 5v14M5 12h14", minus: "M5 12h14",
  search: "M10.5 4a6.5 6.5 0 1 1 0 13 6.5 6.5 0 0 1 0-13zM15.5 15.5L21 21",
  down: "M6 9l6 6 6-6", right: "M9 6l6 6-6 6", updown: "M8 9l4-4 4 4M8 15l4 4 4-4",
  layers: "M12 4l9 5-9 5-9-5zM3 14l9 5 9-5",
  table: "M3 5h18v14H3zM3 10h18M3 15h18M9 5v14",
  style: "M12 3a9 9 0 1 0 0 18c1.5 0 2-1 2-2s-1-1.5-1-2.5 1-1.5 2-1.5h2a4 4 0 0 0 4-4c0-4.4-4-8-9-8zM7.5 11a1 1 0 1 1 0 .1M10 7a1 1 0 1 1 0 .1M15 7.5a1 1 0 1 1 0 .1",
  info: "M12 3a9 9 0 1 1 0 18 9 9 0 0 1 0-18zM12 11v6M12 7.5v.5",
  toolbox: "M3 8h18v11H3zM8 8V5h8v3M3 13h18",
  share: "M12 3v12M7 8l5-5 5 5M5 12v8h14v-8",
  folder: "M3 5h6l2 3h10v11H3z",
  more: "M6 12h.01M12 12h.01M18 12h.01",
  wind: "M3 8h11a3 3 0 1 0-3-3M3 12h15a3 3 0 1 1-3 3M3 16h8",
  pen: "M15 4l5 5L9 20H4v-5zM13 6l5 5",
  lock: "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3",
  lines: "M4 17c4-8 7-1 10-6s4-5 6-6",
  pts: "M7 8a1.6 1.6 0 1 1 0 .1M16 6a1.6 1.6 0 1 1 0 .1M12 15a1.6 1.6 0 1 1 0 .1M18 17a1.6 1.6 0 1 1 0 .1",
  poly: "M5 7l7-3 7 4-1.5 9-8.5 3-5-6z",
  raster: "M4 4h16v16H4zM4 12h16M12 4v16M8 4v16M16 4v16M4 8h16M4 16h16",
  height: "M3 19h18M4 19l5-8 3 4 3-6 5 10",
  image: "M4 5h16v14H4zM4 16l5-5 4 4 3-3 4 4M15 8.5a1 1 0 1 1 0 .1",
  coll: "M4 7h16v12H4zM6 4h12M8 4V3",
  gear: "M12 9a3 3 0 1 1 0 6 3 3 0 0 1 0-6zM12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M4.9 19.1L7 17M17 7l2.1-2.1",
  filter: "M4 5h16l-6 7v6l-4 2v-8z",
  grid: "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z",
  list: "M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01",
  page: "M6 3h9l4 4v14H6zM15 3v4h4",
  frame: "M4 4h16v16H4zM8 8h8v8H8z",
  text: "M5 6V4h14v2M12 4v16M9 20h6",
  // brush modes
  raise: "M12 19V6M7 11l5-5 5 5M4 20h16", lower: "M12 5v13M7 13l5 5 5-5M4 4h16",
  smooth: "M3 14c3-4 6-4 9 0s6 4 9 0", flatten: "M3 16h18M6 12h12M12 4v5M9.5 6.5L12 9l2.5-2.5",
  paint: "M4 20c3 0 5-1.5 5-4a2.5 2.5 0 0 0-5 0c0 1.5-1 3-1 4zM9.5 14.5L20 4",
  warp: "M4 8c4-4 6 4 10 0s4-2 6 0M4 16c4-4 6 4 10 0s4-2 6 0",
  push: "M4 12h13M13 7l5 5-5 5",
  noise: "M3 15l2-4 2 6 2-9 2 7 2-5 2 8 2-6 2 3 2-2",
  carve: "M3 6c4 0 5 12 9 12s5-12 9-12", ridge: "M3 18c4 0 5-12 9-12s5 12 9 12",
  mountains: "M2 19l6-10 3 4 4-8 7 14z", island: "M3 16c3-2 5-6 9-6s6 4 9 6M2 19h20",
  coast: "M4 4c3 3 0 6 3 8s5-1 6 3 2 5 7 5",
  basin: "M3 7c2 8 5 11 9 11s7-3 9-11",
  ocean: "M3 15c2-1 3-1 5 0s3 1 5 0 3-1 5 0 2 1 3 0M12 4v8",
  trench: "M3 8h6l3 10 3-10h6",
  more2: "M5 12h.01M12 12h.01M19 12h.01",
};
function ic(name, cls = "") {
  return `<svg class="i ${cls}" viewBox="0 0 24 24"><path d="${P[name] || ""}"/></svg>`;
}

/* The layers of the sample world, Kareth, top to bottom. */
const LAYERS = [
  { name: "Cities", kind: "pts", color: "#f2efe6", n: 48 },
  { name: "Roads", kind: "lines", color: "#c46a5a", n: 212 },
  { name: "Rivers", kind: "lines", color: "#4f8fb8", n: 96 },
  { name: "Borders", kind: "lines", color: "#8d6fae", n: 31 },
  { name: "Realms", kind: "poly", color: "#b9a37a", n: 14, hidden: true },
  { name: "Coast sketch", kind: "image", color: "#777", n: 0 },
  { name: "Rainfall", kind: "raster", color: "#6aa0c8", n: 0, hidden: true },
  { name: "Height", kind: "height", color: "#a6b98e", n: 0, active: true },
];
const KIND_ICON = { pts: "pts", lines: "lines", poly: "poly", image: "image", raster: "raster", height: "height" };

/* The brush modes in three groups. Sculpt works on each raster, and the other groups need a height layer. */
const MODES = {
  Sculpt: [["Raise", "raise"], ["Lower", "lower"], ["Smooth", "smooth"], ["Flatten", "flatten"], ["Paint", "paint"], ["Warp", "warp"], ["Push", "push"], ["Noise", "noise"]],
  Land: [["Mountains", "mountains"], ["Range", "ridge"], ["Island", "island"], ["Coastline", "coast"], ["Basin", "basin"], ["Plateau", "flatten"], ["Scarp", "trench"], ["Uplift", "raise"], ["Carve", "carve"], ["Ridge", "ridge"], ["Deposit", "lower"], ["Terrace", "flatten"], ["Shape", "smooth"], ["Erode", "carve"], ["Weather", "warp"]],
  "Sea floor": [["Ocean ridge", "ocean"], ["Trench", "trench"], ["Margin", "coast"], ["Abyssal hills", "noise"], ["Seamounts", "mountains"], ["Hotspot track", "pts"], ["Island chain", "island"]],
};

function slider(v, ticks = false) {
  return `<div class="slider${ticks ? " ticks" : ""}"><div class="fill" style="width:${v}%"></div><div class="knob" style="left:${v}%"></div></div>`;
}
function srow(label, v, val, field = false) {
  return `<div class="r"><label>${label}</label><div class="c">${slider(v)}<span class="val${field ? " f" : ""}">${val}</span></div></div>`;
}
function row(label, ctl) { return `<div class="r"><label>${label}</label><div class="c">${ctl}</div></div>`; }
function seg(items, on, cls = "") {
  return `<div class="seg ${cls}">${items.map((t, i) => `<span class="${i === on ? "on" : ""}">${t}</span>`).join("")}</div>`;
}
function popup(text, icon = "") { return `<span class="popup">${icon ? ic(icon, "s") : ""}${text}<span class="chev">${ic("updown")}</span></span>`; }
function lights() { return `<div class="lights"><i></i><i></i><i></i></div>`; }
function note(n, x, y, text) { return `<div class="note" data-n="${n}" style="left:${x}px;top:${y}px">${text}</div>`; }

/* The settings of the Mountains mode, shared by the directions. */
function mountainSettings() {
  return `
  <div class="sect"><h4>Brush</h4>
    ${srow("Size", 38, "420 km")}
    ${srow("Flow", 55, "55%")}
    ${srow("Hardness", 30, "30%")}
    ${row("Pressure", `<span class="switch on"></span><span class="dim" style="font-size:12px">Flow</span>`)}
  </div>
  <div class="sect"><h4>Mountains</h4>
    ${row("Area", seg(["Add", "Subtract"], 0, "full") )}
    ${srow("Relief", 62, "3,800 m", true)}
    ${srow("Plateau", 20, "20%", true)}
    ${srow("Basins", 35, "35%", true)}
    ${srow("Valleys", 58, "58%", true)}
    ${srow("Variance", 44, "44%", true)}
  </div>
  <div class="sect"><h4>Limits</h4>
    ${row("Floor", `<span class="check"></span><span class="field num" style="opacity:.45">−200 m</span>`)}
    ${row("Ceiling", `<span class="check on"></span><span class="field num">6,000 m</span>`)}
  </div>
  <div class="sect"><h4>World</h4>
    ${row("Wind", `<svg width="34" height="34" viewBox="0 0 34 34"><circle cx="17" cy="17" r="15" fill="rgba(0,0,0,.25)" stroke="rgba(255,255,255,.2)"/><path d="M17 17L27 9" stroke="#0a84ff" stroke-width="2" stroke-linecap="round"/><circle cx="17" cy="17" r="2.5" fill="#ddd"/></svg><span class="val" style="text-align:left">W 52°</span>`)}
    ${srow("Rain shadow", 48, "48%")}
    ${row("Seed", `<span class="field num">20417</span>`)}
  </div>`;
}
