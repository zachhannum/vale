/* The interactive prototype of the World workspace. It draws the parts of the static screens from one state, and
   draws them again after each change. The globe is a WebGL canvas that turns. The brush draws only its ring. */
"use strict";
const $ = (s, el = document) => el.querySelector(s), $$ = (s, el = document) => [...el.querySelectorAll(s)];
const clamp = (x, a, b) => Math.max(a, Math.min(b, x));
const round = (x, s) => Math.round(x / s) * s;

/* The settings of the tools: a label, a start value from 0 to 100, and the text of a value. */
const pct = v => Math.round(v) + "%";
const PARAMS = {
  size: ["Size", 38, v => fmtN(Math.max(10, round(Math.pow(v / 100, 1.5) * 1800, 10))) + " km"],
  hard: ["Hardness", 30, pct], flow: ["Flow", 55, pct],
  relief: ["Relief", 62, v => fmtN(round(v * 61.3, 100)) + " m"],
  plateau: ["Plateau", 20, pct], basins: ["Basins", 35, pct], valleys: ["Valleys", 58, pct], variance: ["Variance", 44, pct],
  strength: ["Strength", 50, pct],
  ceiling: ["Ceiling", 75, v => fmtN(round(-6000 + v * 140, 100)) + " m"],
  smooth: ["Smoothing", 40, pct], tol: ["Tolerance", 25, v => Math.round(v / 5) + " px"],
  psize: ["Size", 24, v => fmtN(Math.max(10, round(Math.pow(v / 100, 1.5) * 1800, 10))) + " km"],
  opacity: ["Opacity", 100, pct], width: ["Width", 30, v => (v / 40).toFixed(2).replace(/0$/, "") + " pt"],
};
const valText = k => PARAMS[k][2](S.vals[k]);
const sizeKm = k => Math.max(10, Math.pow(S.vals[k] / 100, 1.5) * 1800);

const S = {
  theme: THEME, space: "world", view: "globe", tool: "sculpt", poly: "polygon", atool: "select",
  mode: "Mountains", recent: ["Coastline", "Smooth", "Basin", "Ocean ridge"], raise: true, measure: "Distance", add: false,
  active: "Height", hidden: new Set(LAYERS.filter(l => l[3]).map(l => l[0])),
  vals: Object.fromEntries(Object.entries(PARAMS).map(([k, p]) => [k, p[1]])), pins: new Set(["size", "relief"]),
  rail: "left",
  docks: { left: [{ tabs: ["layers"], on: "layers" }], right: [{ tabs: ["tool"], on: "tool" }, { tabs: ["style", "layer", "attrs"], on: "style" }], bottom: [] },
  floats: [], hideL: false, hideR: false, fold: {},
  center: [18, -32], zoom: 1, flat: { dx: 0, dy: 0, k: 1 }, sel: null, page: 1,
  pop: null,
};
let VIS = null;

/* Undo and redo of the changes to the settings, the mode, and the layers. */
const HIST = { undo: [], redo: [] };
const snap = () => JSON.stringify({ vals: S.vals, mode: S.mode, raise: S.raise, hidden: [...S.hidden], active: S.active, sel: S.sel, pins: [...S.pins] });
function commit() { HIST.undo.push(snap()); HIST.redo = []; }
function restore(s) { const o = JSON.parse(s); Object.assign(S, o, { hidden: new Set(o.hidden), pins: new Set(o.pins) }); }
function undo(back = true) {
  const [from, to] = back ? [HIST.undo, HIST.redo] : [HIST.redo, HIST.undo];
  if (!from.length) return;
  to.push(snap()); restore(from.pop()); render();
}

/* The tools. */
const KIND = { Cities: "Points", Roads: "Lines", Rivers: "Lines", Borders: "Lines", Realms: "Polygons", "Coast sketch": "Image", Rainfall: "Raster", Height: "Height" };
const COLOR = { Cities: "#f6f1e4", Roads: "#cf8f6a", Rivers: "#5aa5dc", Borders: "#3b3a44", Realms: "#c9a66b" };
const isBrush = () => S.tool === "sculpt" || (S.tool === "polygon" && S.poly === "polybrush");
const sculptMode = () => MODE_GROUPS[0][2].includes(S.mode);

// The panel of the active tool: its title and its groups. A group item is a key of PARAMS, or the arguments of vrow.
function toolPanel() {
  switch (S.tool) {
    case "sculpt": {
      if (sculptMode()) return { title: S.mode, groups: [["size", "hard", "flow"], ["strength"], [["Pen pressure", "Size", 1]]] };
      const shape = S.mode === "Mountains" ? ["relief", "plateau", "basins", "valleys", "variance"] : ["relief", "variance"];
      return { title: S.mode, groups: [["size", "hard", "flow"], shape, [["Floor", "Off"], "ceiling"], [["Pen pressure", "Size", 1], ["Climate", "W 52°"]]] };
    }
    case "polygon": return S.poly === "polybrush"
      ? { title: "Polygon brush", groups: [["psize", "hard"], [["Snap", "Coast", 1]]] }
      : { title: "Polygon", groups: [["smooth"], [["Snap", "Coast, Borders", 1], "tol"]] };
    case "line": return { title: "Line", groups: [["smooth"], [["Snap", "Rivers, Coast", 1], "tol"]] };
    case "point": return { title: "Point", groups: [[["Symbol", "Town", 1]], [["Snap", "Off", 1]]] };
    case "select": return { title: "Select", groups: [] };
    case "vertex": return { title: "Vertex", groups: [[["Snap", "Coast", 1], "tol"]] };
    case "split": return { title: "Split", groups: [[["Attributes", "Copy to both", 1]]] };
    case "measure": return { title: "Measure", groups: [[["Units", "Kilometers", 1]]] };
  }
  return null;
}
const pinnedKeys = () => (toolPanel()?.groups || []).flat().filter(it => typeof it === "string" && S.pins.has(it));

// The settings capsule: the settings of the active tool that are not sliders.
function capsule() {
  const ud = (items, on) => `<span class="ud">${items.map(([k, label]) => `<span class="${k === on ? "on" : ""}" data-act="${k}"${label.startsWith("<") ? "" : ' style="width:auto;padding:0 12px"'}>${label}</span>`).join("")}</span>`;
  if (S.space === "atlas") return S.atool === "select" ? `<span class="pick">${ic("flat")}<b>Inner Sea</b><span class="t2">${ic("down", "sm")}</span></span>
      <span class="chipv"><span>Scale</span><b>1 : 20,400,000</b></span><span class="gbtn">Fit map</span>` : "";
  switch (S.tool) {
    case "sculpt": return `<span class="pick" data-act="modes">${gl(S.mode)}<b>${S.mode}</b><span class="t2">${ic("down", "sm")}</span></span>
      ${ud([["raise", glyphUD(1)], ["lower", glyphUD(0)]], S.raise ? "raise" : "lower")}`;
    case "polygon": return ud([["poly:polygon", ic("polygon")], ["poly:polybrush", ic("polybrush")]], "poly:" + S.poly);
    case "select": return ud([["replace", "Replace"], ["add", "Add"]], S.add ? "add" : "replace") +
      `<span class="sep2 h"></span><span class="gbtn dim">Merge…</span><span class="gbtn dim">Subtract</span><span class="gbtn${S.sel != null ? "" : " dim"}" data-act="delete">Delete</span>`;
    case "measure": return ud([["m:Distance", "Distance"], ["m:Area", "Area"]], "m:" + S.measure);
  }
  return "";
}

/* The panels. */
function layersBody() {
  return `<div style="padding:2px 0">${LAYERS.map(([n, s]) => {
    const off = S.hidden.has(n), sel = n === S.active;
    const eye = off ? `<span class="ey" data-eye="${n}">${ic("eyeoff", "sm")}</span>` : `<span class="ey${sel ? "" : " hov"}" data-eye="${n}">${ic("eye", "sm")}</span>`;
    return `<div class="lyr${off ? " off" : ""}${sel ? " sel" : ""}" data-layer="${n}">${s}<span class="nm">${n}</span>${eye}</div>`;
  }).join("")}</div>`;
}
const item = it => typeof it === "string"
  ? aps(PARAMS[it][0], S.vals[it], valText(it), S.pins.has(it) ? 1 : 0).replace('class="aps"', `class="aps" data-p="${it}"`)
  : vrow(...it);
const groups = gs => gs.map(g => `<div class="group">${g.map(item).join("")}</div>`).join("");
function styleBody() {
  const k = KIND[S.active];
  if (k === "Height") return `<div class="group"><div class="ramp2" style="background:${RAMP}"></div>${vrow("Colors", "Terrain", 1)}</div>
    <div class="group">${vrow("Hillshade", '<span class="sw on"></span>')}${item("opacity")}${vrow("Blend", "Normal", 1)}</div>`;
  if (k === "Image" || k === "Raster") return `<div class="group">${item("opacity")}${vrow("Blend", "Normal", 1)}</div>`;
  const sw = c => `<span class="swatch" style="width:16px;height:16px;border-radius:5px;background:${c}"></span>`;
  return `<div class="group">${k === "Polygons" ? vrow("Fill", sw(COLOR[S.active])) : ""}${vrow(k === "Points" ? "Symbol" : "Stroke", sw(COLOR[S.active]))}${item("width")}</div>
    <div class="group">${item("opacity")}${vrow("Labels", '<span class="sw on"></span>')}</div>`;
}
const layerBody = () => `<div class="group">${vrow("Name", S.active)}${vrow("Kind", KIND[S.active])}</div>
  <div class="group">${vrow("Snap targets", KIND[S.active] === "Height" ? "None" : "Coast", 1)}${vrow("Collection", "All layers", 1)}</div>`;
const hasPanel = p => [...S.docks.left, ...S.docks.right, ...S.docks.bottom, ...S.floats].some(st => st.tabs.includes(p));
const attrsBody = () => (S.sel != null ? realmAttrs(S.sel) : `<div class="empty">No selection.</div>`) +
  (hasPanel("table") ? "" : `<div class="dbtn" data-act="table">Show table</div>`);

const PANEL = {
  layers: { name: () => "Layers", body: layersBody, extra: () => `<span class="coll">All layers${ic("down", "sm")}</span>` },
  tool: { name: () => toolPanel()?.title, body: () => groups(toolPanel().groups) },
  style: { name: () => "Style", body: styleBody }, layer: { name: () => "Layer", body: layerBody }, attrs: { name: () => "Attributes", body: attrsBody },
  table: { name: () => "Realms", body: () => realmTable(S.sel), extra: () => `${TABLE_TOOLS}<span class="ib sm" data-act="closetable">${ic("close", "sm")}</span>` },
};
const visTabs = st => st.tabs.filter(p => p !== "tool" || (S.space === "world" && toolPanel()));
function folded(st) {
  const on = visTabs(st).includes(st.on) ? st.on : visTabs(st)[0];
  if (S.fold[on] != null) return S.fold[on];
  if (["style", "layer", "attrs"].includes(on)) return isBrush();
  if (on === "tool") return !toolPanel().groups.length;
  return false;
}
const allStacks = () => [...Object.entries(S.docks).flatMap(([side, a]) => a.map((st, i) => [side + ":" + i, st])), ...S.floats.map((st, i) => ["float:" + i, st])];
const stackById = id => Object.fromEntries(allStacks())[id];

function stackHTML(st, id, side) {
  const tabs = visTabs(st);
  if (!tabs.length) return "";
  const on = tabs.includes(st.on) ? st.on : tabs[0], f = folded(st);
  const last = side === "right" && id === "right:" + (S.docks.right.length - 1);
  const chev = on === "layers" || on === "table" ? "" : `<span class="chev" data-fold="${on}">${ic(f ? (last ? "up" : "down") : (last ? "down" : "up"), "sm")}</span>`;
  return `<div class="stk ${f ? "fold" : "open"}" data-stk="${id}"><div class="dh">${tabs.map(p => `<span class="dt${p === on ? " on" : ""}" data-tab="${p}">${PANEL[p].name()}</span>`).join("")}
    <span class="grow"></span>${PANEL[on].extra?.() || ""}${chev}</div>${f ? "" : `<div class="sb">${PANEL[on].body()}</div>`}</div>`;
}

/* The rail: the tools, the pinned sliders, and undo and redo. */
const ATLAS_TOOLS = ["hand", "|", "select", "vertex", "|", "frame*", "text*", "|", "measure"];
function hsl(label, v, val) {
  return `<div class="hsl"><span class="vl2">${label}</span><span class="htr"><span class="hfl" style="width:calc(${v}% - ${v / 100 * 22}px + 22px)"></span><i style="left:calc(${v}% - ${v / 100 * 22}px + 11px)"></i></span><span class="vv2">${val}</span></div>`;
}
function railHTML(horiz) {
  const world = S.space === "world", active = world ? S.tool : S.atool;
  const btn = t => {
    if (t === "|") return '<span class="sep2"></span>';
    const n = t.replace("*", ""), icon = n === "polygon" ? S.poly : n;
    return `<span class="ib${n === active ? " on" : ""}${t.includes("*") ? " flyout" : ""}" data-tool="${n}">${ic(icon)}</span>`;
  };
  const pins = world ? pinnedKeys().map(k => {
    const short = valText(k).replace(/ m$/, "");
    return (horiz ? hsl(PARAMS[k][0], S.vals[k], short) : vsl(PARAMS[k][0], S.vals[k], short)).replace(/^<div class="(vsl|hsl)"/, `<div class="$1" data-p="${k}"`);
  }).join("") : "";
  return `<div class="glass rail2${horiz ? " h" : ""}">${(world ? WORLD_TOOLS : ATLAS_TOOLS).map(btn).join("")}${pins ? `<span class="sep2"></span>${pins}` : ""}<span class="sep2"></span>
    <span class="ib" data-act="undo">${ic("undo")}</span><span class="ib" data-act="redo">${ic("redo")}</span></div>`;
}

/* The canvas. */
function globeGeom(vis) {
  const r = Math.min(vis.w, vis.h) * 0.4326 * S.zoom, off = { left: 26, right: -26 }[S.rail] || 0;
  return { cx: vis.x + vis.w / 2 + off, cy: vis.y + vis.h / 2 + ({ top: 26, bottom: -26 }[S.rail] || 4), r };
}
function globeLabels() {
  const { cx, cy, r } = globeGeom(VIS);
  return mapLabels(cx, cy, r, [], !S.hidden.has("Realms"), S.center, !S.hidden.has("Cities"));
}
function canvasHTML(vis) {
  if (S.space === "atlas") return S.page === 1 ? page(vis) : otherPage(vis, S.page);
  if (S.view === "flat") return flatView(vis, { ...S.flat, sel: S.sel === 9, cities: !S.hidden.has("Cities"), realms: !S.hidden.has("Realms") });
  const { cx, cy, r } = globeGeom(vis);
  return `<div class="gshadow" style="left:${cx - r}px;top:${cy - r}px;width:${2 * r}px;height:${2 * r}px;box-shadow:0 30px 90px rgba(0,0,0,${S.theme === "fog" ? .16 : .5})"></div>
    <div id="gslot"></div><div class="labels">${globeLabels()}</div>`;
}
// The other pages of the atlas: the paper and the map of the page, without the frame selected.
function otherPage(vis, i) {
  const s = Math.min(2, (vis.w - 56 - 40) / 420), PW = 420 * s, PH = 297 * s;
  const PX = vis.x + 56 + (vis.w - 56 - PW) / 2, PY = vis.y + (vis.h - PH) / 2 + 20;
  return `<div class="paper" style="left:${PX}px;top:${PY}px;width:${PW}px;height:${PH}px">
    <div class="frame" style="left:${12 * s}px;top:${12 * s}px;width:${286 * s}px;height:${273 * s}px"><img src="assets/${PAGES[i][1]}" style="width:100%;height:100%;object-fit:cover"></div>
    <div style="position:absolute;left:${306 * s}px;top:${12 * s}px;width:${102 * s}px"><div class="ttl">${PAGES[i][0]}</div></div></div>`;
}

/* The whole window, from the state. */
function render() {
  document.body.className = "t-" + S.theme;
  const WW = innerWidth, WH = innerHeight, { TB, M, LW, RW } = L, BH = 236, world = S.space === "world";
  const shown = a => a.some(st => visTabs(st).length);
  const lOn = !S.hideL && (!world || shown(S.docks.left)), rOn = !S.hideR && (!world || shown(S.docks.right)), bOn = world && shown(S.docks.bottom);
  const vis = VIS = { x: lOn ? M + LW + M : M, y: TB, r: rOn ? WW - M - RW - M : WW - M, b: bOn ? WH - M - BH - M : WH };
  vis.w = vis.r - vis.x; vis.h = vis.b - vis.y;
  const horiz = S.rail === "top" || S.rail === "bottom";
  const railPos = { left: `left:${vis.x + 4}px;top:${TB + 10}px`, right: `left:${vis.r - 56}px;top:${TB + 10}px`, top: `left:${vis.x + 10}px;top:${TB + 6}px`, bottom: `left:${vis.x + 10}px;top:${vis.b - 58}px` }[S.rail];
  const set = capsule();
  const view = world ? `<span class="ib sm${S.view === "globe" ? " on" : ""}" data-act="globe">${ic("globe")}</span><span class="ib sm${S.view === "flat" ? " on" : ""}" data-act="flat">${ic("flat")}</span><span class="sep2 h"></span>` : "";
  const dock = (side, stacks, box) => `<div class="slab dock2 dk-${side}" style="${box}">${stacks.map((st, i) => stackHTML(st, side + ":" + i, side)).join("")}</div>`;
  const cvsCls = S.space === "world" && (isBrush() ? "brush" : S.tool === "hand" ? "grab" : "") || (S.atool === "hand" && !world ? "grab" : "");
  W.innerHTML = `
    <div class="cvs ${cvsCls}" style="left:0;top:0;right:0;bottom:0">${canvasHTML(vis)}<div class="cursor" id="ring" style="display:none"><div class="in"></div><div class="x"></div></div></div>
    ${railHTML(horiz).replace('class="glass rail2', `style="${railPos}" class="glass rail2`)}
    ${set ? `<div class="glass flex set2" style="left:0;top:0">${set}</div>` : ""}
    <div class="glass flex" style="left:${vis.r - 4}px;transform:translateX(-100%);top:${vis.b - 48 - (S.rail === "bottom" ? 58 : 0)}px;height:36px;padding:0 4px;gap:0">${view}<span class="ib sm" data-act="zoomout">${ic("minus")}</span><span class="ib sm" data-act="zoomin">${ic("plus")}</span></div>
    ${titlebar(S.space).replace('class="tbar"', 'class="tbar clear"')}
    ${lOn ? (world ? dock("left", S.docks.left, `left:${M}px;top:${TB}px;bottom:${M}px;width:${LW}px`) : `<div class="slab dock2" style="left:${M}px;top:${TB}px;bottom:${M}px;width:${LW}px">${PAGES_PANEL(S.page)}</div>`) : ""}
    ${rOn ? (world ? dock("right", S.docks.right, `left:${WW - M - RW}px;top:${TB}px;bottom:${M}px;width:${RW}px`) : `<div class="slab dock2" style="left:${WW - M - RW}px;top:${TB}px;bottom:${M}px;width:${RW}px">${FRAME_PANEL}</div>`) : ""}
    ${bOn ? dock("bottom", S.docks.bottom, `left:${vis.x}px;width:${vis.w}px;bottom:${M}px;height:${BH}px`) : ""}
    ${world ? S.floats.map((st, i) => `<div class="slab dock2 float" style="left:${st.x}px;top:${st.y}px;width:${st.w}px;height:${st.h}px">${stackHTML(st, "float:" + i, "float")}</div>`).join("") : ""}`;
  wireTitlebar();
  fitRail(horiz);
  placeCapsule();
  if (world && S.view === "globe") { $("#gslot").replaceWith(GLOBE.cv); drawGlobe(); }
  if (S.pop === "modes") openModes();
  if (S.pop === "menu") openMenu();
}
let queued = false;
const later = () => { if (!queued) { queued = true; requestAnimationFrame(() => { queued = false; render(); }); } };

function wireTitlebar() {
  const tb = $(".tbar");
  for (const b of $$(".ib", tb)) {
    const d = b.querySelector("path")?.getAttribute("d");
    if (d === I.panelL) { b.dataset.act = "hideL"; b.classList.toggle("off", S.hideL); }
    if (d === I.panelR) { b.dataset.act = "hideR"; b.classList.toggle("off", S.hideR); }
  }
  $(".world", tb).dataset.act = "menu";
  for (const s of $$(".seg span", tb)) s.dataset.act = "space:" + s.textContent.toLowerCase();
}
// The pinned sliders get shorter when the rail is longer than its edge of the canvas.
function fitRail(horiz) {
  const rail = $(".rail2"), tr = $$(".vtr, .htr", rail);
  if (!tr.length) return;
  const b = rail.getBoundingClientRect(), over = horiz ? b.right - (VIS.r - 8) : b.bottom - (VIS.b - 8);
  if (over <= 0) return;
  const len = Math.max(44, 104 - over / tr.length);
  for (const t of tr) t.style[horiz ? "width" : "height"] = len + "px";
}
// The settings capsule sits level with the active tool, beside the rail.
function placeCapsule() {
  const on = $(".rail2 .ib.on"), set = $(".set2"), rail = $(".rail2");
  if (!set) return;
  if (!on) { set.style.display = "none"; return; }
  const b = on.getBoundingClientRect(), r = rail.getBoundingClientRect(), w = set.offsetWidth, h = set.offsetHeight;
  let x, y;
  if (S.rail === "left") { x = r.right + 6; y = b.top + b.height / 2 - h / 2; }
  else if (S.rail === "right") { x = r.left - 6 - w; y = b.top + b.height / 2 - h / 2; }
  else { x = clamp(b.left + b.width / 2 - w / 2, VIS.x + 4, VIS.r - 4 - w); y = S.rail === "top" ? r.bottom + 6 : r.top - 6 - h; }
  set.style.left = x + "px"; set.style.top = y + "px";
}

/* Popovers: the list of the brush modes, and the world menu. */
function openModes() {
  const set = $(".set2");
  if (!set || S.tool !== "sculpt") { S.pop = null; return; }
  const sb = set.getBoundingClientRect();
  const row = n => `<div class="mrow${n === S.mode ? " on" : ""}" data-mode="${n}">${gl(n)}<span>${n}</span></div>`;
  const [sc, land, sea] = MODE_GROUPS;
  W.insertAdjacentHTML("beforeend", `<div class="glass card modes2" id="modes" style="left:0;width:640px;top:0">
    <div class="recent">${S.recent.map(n => `<span class="chip" data-mode="${n}">${gl(n)}${n}</span>`).join("")}</div>
    <div class="msearch">${ic("search", "sm")}<input placeholder="Search" spellcheck="false"></div>
    <div class="mcols">
      <div><div class="mh">Sculpt</div>${sc[2].map(row).join("")}</div>
      <div class="land"><div class="mh">Land</div><div class="two"><div>${land[2].slice(0, 8).map(row).join("")}</div><div>${land[2].slice(8).map(row).join("")}</div></div></div>
      <div><div class="mh">Sea floor</div>${sea[2].map(row).join("")}</div>
    </div></div>`);
  const m = $("#modes"), w = m.offsetWidth, h = m.offsetHeight;
  let x = S.rail === "right" ? sb.right - w : sb.left, y = S.rail === "bottom" ? sb.top - 8 - h : sb.bottom + 8;
  if (S.rail === "left" || S.rail === "right") y = clamp(y, 48, innerHeight - h - 8);
  m.style.left = clamp(x, 8, innerWidth - w - 8) + "px"; m.style.top = y + "px";
  $("input", m).focus();
}
function filterModes(q) {
  q = q.trim().toLowerCase();
  const m = $("#modes");
  $(".recent", m).style.display = q ? "none" : "";
  $(".two", m).style.display = q ? "block" : "";
  for (const r of $$(".mrow", m)) r.style.display = !q || r.dataset.mode.toLowerCase().includes(q) ? "" : "none";
  for (const col of $$(".mcols > div", m)) col.style.display = $$(".mrow", col).some(r => r.style.display === "") ? "" : "none";
}
function openMenu() {
  const b = $(".tbar .world").getBoundingClientRect();
  const it = (label, act, k = "") => `<div class="mi" data-act="${act}">${label}<span class="k">${k}</span></div>`;
  const ck = t => S.theme === t ? ic("check", "sm") : "";
  W.insertAdjacentHTML("beforeend", `<div class="glass card menu2" id="menu" style="left:${b.left}px;top:${b.bottom + 4}px">
    ${it("New world…", "close")}${it("Open…", "close", OS === "mac" ? "⌘O" : "Ctrl+O")}<div class="ms"></div>
    ${it("Export…", "close", OS === "mac" ? "⌘E" : "Ctrl+E")}<div class="ms"></div>
    ${it("Stone", "theme:stone", ck("stone"))}${it("Fog", "theme:fog", ck("fog"))}<div class="ms"></div>
    ${it("Close world", "close")}</div>`);
}

/* The live globe: an orthographic view of the flat map, drawn by WebGL. The rivers and the borders are separate
   textures, so the Rivers and the Borders layers can hide them. */
const GLOBE = { cv: Object.assign(document.createElement("canvas"), { id: "globe" }), gl: null, ready: false };
function globeInit() {
  const gl = GLOBE.gl = GLOBE.cv.getContext("webgl", { premultipliedAlpha: true, antialias: false });
  if (!gl) return;
  const sh = (type, src) => { const s = gl.createShader(type); gl.shaderSource(s, src); gl.compileShader(s); if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) console.error(gl.getShaderInfoLog(s)); return s; };
  const p = GLOBE.prog = gl.createProgram();
  gl.attachShader(p, sh(gl.VERTEX_SHADER, "attribute vec2 a; void main() { gl_Position = vec4(a, 0., 1.); }"));
  gl.attachShader(p, sh(gl.FRAGMENT_SHADER, `precision highp float;
    uniform sampler2D T, R, B; uniform vec2 c; uniform float r, la0, lo0, showR, showB, px;
    const float PI = 3.14159265;
    void main() {
      vec2 q = (gl_FragCoord.xy - c) / r; float r2 = dot(q, q);
      if (r2 > 1.0) discard;
      float z = sqrt(max(0., 1. - r2));
      float lat = asin(clamp(z * sin(la0) + q.y * cos(la0), -1., 1.));
      float lon = lo0 + atan(q.x, z * cos(la0) - q.y * sin(la0));
      vec2 uv = vec2(fract((lon + PI) / (2. * PI)), (PI / 2. - lat) / PI);
      vec3 col = texture2D(T, uv).rgb;
      vec4 b = texture2D(B, uv); col = mix(col, b.rgb, b.a * showB);
      vec4 rv = texture2D(R, uv); col = mix(col, rv.rgb, rv.a * showR);
      // The graticule every 15 degrees, about one pixel wide, as in the globe of gen/terrain.py.
      float fw = px / max(z, .2) * 57.3 / 15. * .6;
      float glat = degrees(lat) / 15., glon = degrees(lon) / 15.;
      float line = max(step(abs(glat - floor(glat + .5)), fw), step(abs(glon - floor(glon + .5)), fw / max(cos(lat), .15)) * step(abs(degrees(lat)), 75.));
      col = mix(col, vec3(1.), .045 * line);
      col *= .78 + .22 * pow(z, .45);
      float a = clamp((1. - sqrt(r2)) * r / 1.2, 0., 1.);
      gl_FragColor = vec4(col * a, a);
    }`));
  gl.linkProgram(p);
  const buf = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, buf);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
  const load = src => new Promise(ok => { const im = new Image(); im.onload = () => ok(im); im.src = src; });
  Promise.all([load("assets/world-flat.png"), load("assets/world-flat-base.png")]).then(([flat, base]) => {
    const w = flat.width, h = flat.height, c = Object.assign(document.createElement("canvas"), { width: w, height: h }), x = c.getContext("2d", { willReadFrequently: true });
    x.drawImage(flat, 0, 0); const a = x.getImageData(0, 0, w, h).data;
    x.drawImage(base, 0, 0); const b = x.getImageData(0, 0, w, h).data;
    // The vectors are the pixels where the base map differs from the terrain. The rivers are the blue ones.
    const rv = new Uint8Array(w * h * 4), bd = new Uint8Array(w * h * 4);
    for (let i = 0; i < a.length; i += 4) {
      const d = Math.abs(b[i] - a[i]) + Math.abs(b[i + 1] - a[i + 1]) + Math.abs(b[i + 2] - a[i + 2]);
      if (d < 10) continue;
      const o = b[i + 2] > b[i] + 30 && b[i + 2] > 110 ? rv : bd;
      o[i] = b[i]; o[i + 1] = b[i + 1]; o[i + 2] = b[i + 2]; o[i + 3] = Math.min(255, d * 4);
    }
    const tex = (unit, src) => {
      const t = gl.createTexture(); gl.activeTexture(gl.TEXTURE0 + unit); gl.bindTexture(gl.TEXTURE_2D, t);
      if (src instanceof Uint8Array) gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, src);
      else gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, src);
      for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, k, v);
    };
    tex(0, flat); tex(1, rv); tex(2, bd);
    GLOBE.ready = true; drawGlobe();
  });
}
function drawGlobe() {
  const gl = GLOBE.gl;
  if (!gl || !GLOBE.ready || !VIS || S.space !== "world" || S.view !== "globe") return;
  const dpr = devicePixelRatio || 1, cv = GLOBE.cv, WW = innerWidth, WH = innerHeight;
  if (cv.width !== WW * dpr || cv.height !== WH * dpr) { cv.width = WW * dpr; cv.height = WH * dpr; cv.style.width = WW + "px"; cv.style.height = WH + "px"; }
  const { cx, cy, r } = globeGeom(VIS), p = GLOBE.prog, u = n => gl.getUniformLocation(p, n);
  gl.viewport(0, 0, cv.width, cv.height); gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT);
  gl.useProgram(p);
  const loc = gl.getAttribLocation(p, "a"); gl.enableVertexAttribArray(loc); gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
  gl.uniform1i(u("T"), 0); gl.uniform1i(u("R"), 1); gl.uniform1i(u("B"), 2);
  gl.uniform2f(u("c"), cx * dpr, (WH - cy) * dpr); gl.uniform1f(u("r"), r * dpr); gl.uniform1f(u("px"), 1 / (r * dpr));
  gl.uniform1f(u("la0"), S.center[0] * Math.PI / 180); gl.uniform1f(u("lo0"), S.center[1] * Math.PI / 180);
  gl.uniform1f(u("showR"), S.hidden.has("Rivers") ? 0 : 1); gl.uniform1f(u("showB"), S.hidden.has("Borders") ? 0 : 1);
  gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
}
// After a turn or a zoom of the globe, only the globe and its labels change.
function redrawGlobe() {
  const { cx, cy, r } = globeGeom(VIS), sh = $(".gshadow");
  if (sh) Object.assign(sh.style, { left: cx - r + "px", top: cy - r + "px", width: 2 * r + "px", height: 2 * r + "px" });
  const lb = $(".cvs .labels"); if (lb) lb.innerHTML = globeLabels();
  drawGlobe();
}

/* The brush ring follows the pointer over the canvas. Its size is the Size of the brush, at the scale of the map. */
function moveRing(e) {
  const ring = $("#ring");
  if (!ring) return;
  const over = e.target.closest?.(".cvs") && S.space === "world" && isBrush();
  if (!over || (D && D.kind !== "paint")) { ring.style.display = "none"; return; }
  const kmPx = S.view === "globe" ? globeGeom(VIS).r / 6371 : VIS.h * S.flat.k / ((FX[3] - FX[2]) * 111);
  const rr = Math.max(6, sizeKm(S.tool === "sculpt" ? "size" : "psize") * 2.2 * kmPx), h = S.vals.hard / 100;
  Object.assign(ring.style, { display: "block", left: e.clientX - rr + "px", top: e.clientY - rr + "px", width: 2 * rr + "px", height: 2 * rr + "px" });
  ring.firstChild.style.inset = rr * (1 - h) * .43 + "px";
}

/* Drags: a slider, the globe or the flat map, the rail, and a panel by its tab. */
let D = null, SPACE = false;
const dndLayer = () => $("#dnd") || document.body.appendChild(Object.assign(document.createElement("div"), { id: "dnd" }));

function sliderAt(e) {
  const { key, rect, dir } = D;
  const v = dir === "v" ? (rect.bottom - 11 - e.clientY) / (rect.height - 22) : (e.clientX - rect.left - 11) / (rect.width - 22);
  S.vals[key] = clamp(v * 100, 0, 100); later();
}

function railZones() {
  const v = VIS;
  return { left: { x: v.x + 4, y: v.y + 10, w: 52, h: v.h - 20 }, right: { x: v.r - 56, y: v.y + 10, w: 52, h: v.h - 20 },
    top: { x: v.x + 10, y: v.y + 6, w: v.w - 20, h: 52 }, bottom: { x: v.x + 10, y: v.b - 58, w: v.w - 20, h: 52 } };
}
function railDrag(e) {
  const rail = $(".rail2"), z = railZones();
  rail.classList.add("drag"); rail.style.transform = `translate(${e.clientX - D.x}px, ${e.clientY - D.y}px)`;
  const d = { left: e.clientX - VIS.x, right: VIS.r - e.clientX, top: e.clientY - VIS.y, bottom: VIS.b - e.clientY };
  D.edge = Object.keys(d).reduce((a, b) => d[a] <= d[b] ? a : b);
  dndLayer().innerHTML = Object.entries(z).map(([k, r]) => `<div class="zone2${k === D.edge ? " lit" : ""}" style="left:${r.x}px;top:${r.y}px;width:${r.w}px;height:${r.h}px;border-radius:26px"></div>`).join("");
}

// The drop targets of a panel: the tabs of each stack, a split of each docked stack, each empty dock edge, and the canvas.
function panelTargets() {
  const T = [], { TB, M } = L, WW = innerWidth, WH = innerHeight;
  for (const el of $$("[data-stk]")) {
    const id = el.dataset.stk, st = stackById(id), side = id.split(":")[0], own = st === D.from, alone = own && D.from.tabs.length === 1;
    const r = el.getBoundingClientRect(), hd = $(".dh", el).getBoundingClientRect(), tabs = $$(".dt", el), lt = tabs[tabs.length - 1].getBoundingClientRect();
    if (!own) T.push({ type: "tab", st, hit: hd, show: { x: lt.right + 6, y: hd.top + (hd.height - 22) / 2 } });
    if (side === "float" || alone) continue;
    const body = { left: r.left, top: hd.bottom, right: r.right, bottom: r.bottom, width: r.width, height: r.bottom - hd.bottom };
    if (side === "bottom") {
      T.push({ type: "split", st, where: 0, hit: { ...body, right: r.left + r.width / 2 }, show: { x: r.left + 6, y: r.top + 6, w: r.width / 2 - 9, h: r.height - 12 } });
      T.push({ type: "split", st, where: 1, hit: { ...body, left: r.left + r.width / 2 }, show: { x: r.left + r.width / 2 + 3, y: r.top + 6, w: r.width / 2 - 9, h: r.height - 12 } });
    } else {
      const mid = el.classList.contains("fold") ? r.top + r.height / 2 : hd.bottom + body.height / 2, h = Math.max(120, body.height / 2 - 9);
      T.push({ type: "split", st, where: 0, hit: { ...body, top: r.top, bottom: mid }, show: { x: r.left + 6, y: r.top + 6, w: r.width - 12, h: Math.min(h, 160) } });
      T.push({ type: "split", st, where: 1, hit: { ...body, top: Math.max(mid, hd.bottom), bottom: r.bottom }, show: { x: r.left + 6, y: r.bottom - 6 - Math.min(h, 160), w: r.width - 12, h: Math.min(h, 160) } });
    }
  }
  const empty = side => !S.docks[side].some(st => visTabs(st).length && !(st === D.from && D.from.tabs.length === 1));
  const edges = { left: { x: M, y: TB, w: 40, h: WH - TB - M }, right: { x: WW - M - 40, y: TB, w: 40, h: WH - TB - M }, bottom: { x: VIS.x, y: WH - M - 40, w: VIS.w, h: 40 } };
  for (const side of ["left", "right", "bottom"]) {
    if ((side === "left" && S.hideL) || (side === "right" && S.hideR) || !empty(side)) continue;
    const z = edges[side];
    T.push({ type: "edge", side, hit: { left: z.x - 20, top: z.y, right: z.x + z.w + 20, bottom: z.y + z.h }, show: z });
  }
  return T;
}
function panelDrag(e) {
  const x = e.clientX, y = e.clientY, T = D.targets;
  const inside = h => x >= h.left && x <= h.right && y >= h.top && y <= h.bottom;
  const over = document.elementsFromPoint(x, y).find(el => el.closest?.(".slab, .glass") && !el.closest("#dnd"));
  D.target = T.find(t => t.type === "tab" && inside(t.hit)) || T.find(t => t.type === "edge" && inside(t.hit)) || T.find(t => t.type === "split" && inside(t.hit)) ||
    (over ? null : { type: "float", x: x - 40, y: y - 18 });
  const name = PANEL[D.panel].name();
  let h = T.filter(t => t.type === "tab").map(t => `<div class="tabslot${t === D.target ? " lit" : ""}" style="left:${t.show.x}px;top:${t.show.y}px">${t === D.target ? name : "Tab"}</div>`).join("");
  h += T.filter(t => t.type === "edge").map(t => `<div class="zone2${t === D.target ? " lit" : ""}" style="left:${t.show.x}px;top:${t.show.y}px;width:${t.show.w}px;height:${t.show.h}px">${ic(t.side === "bottom" ? "panelB" : t.side === "left" ? "panelL" : "panelR")}</div>`).join("");
  const t = D.target;
  if (t?.type === "split") h += `<div class="split3" style="left:${t.show.x}px;top:${t.show.y}px;width:${t.show.w}px;height:${t.show.h}px">${name}</div>`;
  if (t?.type === "float") h += `<div class="zone2 float lit" style="left:${t.x}px;top:${t.y}px;width:300px;height:180px">Float</div>`;
  h += `<div class="glass ghost flex" style="left:${x + 12}px;top:${y + 8}px;height:30px;padding:0 12px;gap:7px"><b style="font-weight:600">${name}</b></div>`;
  dndLayer().innerHTML = h;
}
function dropPanel() {
  const t = D.target, p = D.panel, from = D.from;
  if (!t) return;
  from.tabs = from.tabs.filter(x => x !== p); if (from.on === p) from.on = from.tabs[0];
  const fresh = () => ({ tabs: [p], on: p });
  if (t.type === "tab") { t.st.tabs.push(p); t.st.on = p; }
  if (t.type === "split") { const a = [...Object.values(S.docks)].find(a => a.includes(t.st)); a.splice(a.indexOf(t.st) + t.where, 0, fresh()); }
  if (t.type === "edge") S.docks[t.side].push(fresh());
  if (t.type === "float") S.floats.push({ ...fresh(), x: t.x, y: Math.max(L.TB, t.y), w: 300, h: p === "table" ? 260 : 380 });
  for (const k in S.docks) S.docks[k] = S.docks[k].filter(st => st.tabs.length);
  S.floats = S.floats.filter(st => st.tabs.length);
  S.fold[p] = false;
}

// Pick the realm whose center is nearest to a point of the flat map, if it is near.
function pickFlat(e) {
  const k = S.flat.k, ih = VIS.h * k, iw = ih * (FX[1] - FX[0]) / (FX[3] - FX[2]);
  const ox = VIS.x + (VIS.w - iw) / 2 + S.flat.dx, oy = VIS.y + (VIS.h - ih) / 2 + S.flat.dy;
  const lon = FX[0] + (e.clientX - ox) / iw * (FX[1] - FX[0]), lat = FX[3] - (e.clientY - oy) / ih * (FX[3] - FX[2]);
  let best = null, bd = 7;
  PLACES.realms.forEach((r, i) => { const d = Math.hypot(r.lat - lat, (r.lon - lon) * Math.cos(lat * Math.PI / 180)); if (d < bd) { bd = d; best = i; } });
  return best;
}

function setTool(t) {
  if (S.space === "atlas") { S.atool = t; render(); return; }
  if (t === S.tool) { if (t === "sculpt") { S.pop = S.pop === "modes" ? null : "modes"; render(); } return; }
  S.tool = t; S.fold = {}; S.pop = null;
  const props = S.docks.right.find(st => st.tabs.includes("attrs"));
  if (t === "select" && props) props.on = "attrs";
  render();
}

/* Events. */
addEventListener("pointerdown", e => {
  const t = e.target;
  // A press outside a popover closes it. The press goes on to its target.
  if (S.pop && !t.closest("#modes, #menu, .set2 .pick, .tbar .world")) { S.pop = null; $("#modes")?.remove(); $("#menu")?.remove(); }
  if (e.button === 0 && t.closest(".avl")) return;
  const sl = t.closest(".atr, .vtr, .htr");
  if (sl && e.button === 0) {
    commit();
    D = { kind: "slider", key: sl.closest("[data-p]").dataset.p, rect: sl.getBoundingClientRect(), dir: sl.classList.contains("vtr") ? "v" : "h" };
    sliderAt(e); e.preventDefault(); return;
  }
  const tab = t.closest(".dt[data-tab]");
  if (tab && S.space === "world" && e.button === 0) { D = { kind: "tab", panel: tab.dataset.tab, from: stackById(tab.closest("[data-stk]").dataset.stk), x: e.clientX, y: e.clientY }; return; }
  const rail = t.closest(".rail2");
  if (rail && !t.closest(".ib, .vsl, .hsl") && e.button === 0) { D = { kind: "rail", x: e.clientX, y: e.clientY }; e.preventDefault(); return; }
  if (t.closest(".cvs")) {
    const world = S.space === "world";
    const pan = e.button === 1 || e.button === 2 || SPACE || (world ? S.tool === "hand" : S.atool === "hand");
    if (world && pan) { D = { kind: "pan", x: e.clientX, y: e.clientY, c: [...S.center], f: { ...S.flat } }; $(".cvs").classList.add("down"); e.preventDefault(); return; }
    if (world && isBrush() && e.button === 0) { $("#ring")?.classList.add("down"); D = { kind: "paint" }; return; }
    if (world && S.tool === "select" && e.button === 0) { commit(); S.sel = S.view === "flat" ? pickFlat(e) : null; render(); }
  }
});
addEventListener("pointermove", e => {
  moveRing(e);
  if (!D) return;
  if (D.kind === "slider") sliderAt(e);
  else if (D.kind === "pan") {
    const dx = e.clientX - D.x, dy = e.clientY - D.y;
    if (S.view === "globe") {
      const r = globeGeom(VIS).r, k = 180 / Math.PI / r;
      S.center = [clamp(D.c[0] + dy * k, -85, 85), ((D.c[1] - dx * k / Math.max(.2, Math.cos(S.center[0] * Math.PI / 180)) + 540) % 360) - 180];
      redrawGlobe();
    } else { S.flat.dx = D.f.dx + dx; S.flat.dy = D.f.dy + dy; later(); }
  } else if (D.kind === "rail") railDrag(e);
  else if (D.kind === "tab") {
    if (!D.targets && Math.hypot(e.clientX - D.x, e.clientY - D.y) < 5) return;
    D.targets ||= panelTargets(); panelDrag(e);
  }
});
addEventListener("pointerup", e => {
  const d = D; D = null;
  $(".cvs")?.classList.remove("down"); $("#ring")?.classList.remove("down");
  if (!d) return;
  if (d.kind === "rail") { dndLayer().innerHTML = ""; if (d.edge) S.rail = d.edge; render(); }
  if (d.kind === "tab") {
    dndLayer().innerHTML = "";
    if (d.targets) { D = d; dropPanel(); D = null; render(); }
    else { d.from.on = d.panel; if (S.fold[d.panel] || folded(d.from)) S.fold[d.panel] = false; render(); }
  }
});
addEventListener("contextmenu", e => { if (e.target.closest(".cvs")) e.preventDefault(); });
addEventListener("wheel", e => {
  if (!e.target.closest(".cvs") || S.space !== "world") return;
  e.preventDefault();
  const f = Math.exp(-e.deltaY * .0015);
  if (S.view === "globe") { S.zoom = clamp(S.zoom * f, .4, 4); redrawGlobe(); }
  else {
    const k = clamp(S.flat.k * f, .5, 6), g = k / S.flat.k, cx = VIS.x + VIS.w / 2, cy = VIS.y + VIS.h / 2;
    S.flat.dx = (S.flat.dx - (e.clientX - cx)) * g + (e.clientX - cx); S.flat.dy = (S.flat.dy - (e.clientY - cy)) * g + (e.clientY - cy); S.flat.k = k; later();
  }
}, { passive: false });

addEventListener("click", e => {
  const t = e.target;
  const act = t.closest("[data-act]")?.dataset.act;
  if (t.closest("[data-tool]")) return setTool(t.closest("[data-tool]").dataset.tool);
  if (t.closest("[data-mode]")) {
    const m = t.closest("[data-mode]").dataset.mode;
    commit(); if (m !== S.mode) { S.recent = [S.mode, ...S.recent.filter(x => x !== m && x !== S.mode)].slice(0, 4); S.mode = m; }
    S.pop = null; return render();
  }
  if (t.closest(".apin")) { const k = t.closest("[data-p]").dataset.p; commit(); S.pins.has(k) ? S.pins.delete(k) : S.pins.add(k); return render(); }
  if (t.closest("[data-eye]")) { const n = t.closest("[data-eye]").dataset.eye; commit(); S.hidden.has(n) ? S.hidden.delete(n) : S.hidden.add(n); return render(); }
  if (t.closest("[data-layer]")) { commit(); S.active = t.closest("[data-layer]").dataset.layer; return render(); }
  if (t.closest("[data-fold]")) { const p = t.closest("[data-fold]").dataset.fold, st = allStacks().find(([, s]) => s.tabs.includes(p))[1]; S.fold[p] = !folded(st); return render(); }
  if (t.closest("[data-realm]")) { commit(); S.sel = +t.closest("[data-realm]").dataset.realm; return render(); }
  if (t.closest("[data-page]")) { S.page = +t.closest("[data-page]").dataset.page; return render(); }
  if (t.closest(".avl")) return editValue(t.closest(".avl"));
  if (!act) return;
  if (act === "modes") { S.pop = S.pop === "modes" ? null : "modes"; return render(); }
  if (act === "menu") { S.pop = S.pop === "menu" ? null : "menu"; return render(); }
  if (act.startsWith("theme:")) { S.theme = act.slice(6); S.pop = null; return render(); }
  if (act.startsWith("space:")) { S.space = act.slice(6); S.pop = null; return render(); }
  if (act.startsWith("poly:")) { S.poly = act.slice(5); S.fold = {}; return render(); }
  if (act.startsWith("m:")) { S.measure = act.slice(2); return render(); }
  const A = {
    close: () => { S.pop = null; }, raise: () => { S.raise = true; }, lower: () => { S.raise = false; },
    replace: () => { S.add = false; }, add: () => { S.add = true; }, delete: () => { S.sel = null; },
    undo: () => undo(true), redo: () => undo(false),
    hideL: () => { S.hideL = !S.hideL; }, hideR: () => { S.hideR = !S.hideR; },
    globe: () => { S.view = "globe"; }, flat: () => { S.view = "flat"; },
    zoomin: () => { if (S.view === "globe") S.zoom = clamp(S.zoom * 1.25, .4, 4); else S.flat.k = clamp(S.flat.k * 1.25, .5, 6); },
    zoomout: () => { if (S.view === "globe") S.zoom = clamp(S.zoom / 1.25, .4, 4); else S.flat.k = clamp(S.flat.k / 1.25, .5, 6); },
    table: () => { S.docks.bottom.push({ tabs: ["table"], on: "table" }); },
    closetable: () => { for (const k in S.docks) S.docks[k] = S.docks[k].map(st => ({ ...st, tabs: st.tabs.filter(p => p !== "table"), on: st.on === "table" ? st.tabs.find(p => p !== "table") : st.on })).filter(st => st.tabs.length); S.floats = S.floats.filter(st => !st.tabs.includes("table")); },
  };
  if (act === "delete") commit();
  if (A[act]) { A[act](); if (act !== "undo" && act !== "redo") render(); }
});
addEventListener("input", e => { if (e.target.closest("#modes")) filterModes(e.target.value); });
addEventListener("keydown", e => {
  if (e.target.tagName === "INPUT") {
    if (e.key === "Escape") { S.pop = null; render(); }
    if (e.key === "Enter" && e.target.closest("#modes")) { const r = $$("#modes .mrow").find(r => r.style.display === ""); if (r) r.click(); }
    return;
  }
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "z") { e.preventDefault(); return undo(!e.shiftKey); }
  if (e.key === " ") { SPACE = true; e.preventDefault(); }
  if (e.key === "Escape" && S.pop) { S.pop = null; render(); }
  const keys = { h: "hand", b: "sculpt", l: "line", p: "polygon", n: "point", v: "select", a: "vertex", m: "measure" };
  if (!e.metaKey && !e.ctrlKey && keys[e.key] && S.space === "world") setTool(keys[e.key]);
});
addEventListener("keyup", e => { if (e.key === " ") SPACE = false; });
addEventListener("resize", later);

// Type a value: the slider takes the value whose text is nearest to the typed number.
function editValue(el) {
  const key = el.closest("[data-p]").dataset.p, inp = document.createElement("input");
  inp.value = valText(key); el.textContent = ""; el.appendChild(inp); inp.select();
  const num = s => parseFloat(String(s).replace(/,/g, ""));
  const done = ok => {
    if (!inp.isConnected) return;
    const n = num(inp.value);
    if (ok && !isNaN(n)) {
      let best = S.vals[key], bd = Infinity;
      for (let v = 0; v <= 100; v += .25) { const d = Math.abs(num(PARAMS[key][2](v)) - n); if (d < bd) { bd = d; best = v; } }
      commit(); S.vals[key] = best;
    }
    render();
  };
  inp.addEventListener("keydown", e => { if (e.key === "Enter") done(true); if (e.key === "Escape") done(false); });
  inp.addEventListener("blur", () => done(true));
}

globeInit();
document.fonts.load("italic 15px InstSerif").then(() => document.fonts.load("600 12px Inst")).then(() => {
  const h = location.hash.slice(1);
  // A start state from the hash, for the pictures: #select, #flat, #modes, #atlas, #rail-top, #fog.
  for (const k of h.split(",")) {
    if (k === "select") { S.tool = "select"; S.view = "flat"; S.sel = 9; S.docks.right[1].on = "attrs"; S.active = "Realms"; S.hidden.delete("Realms"); S.docks.bottom.push({ tabs: ["table"], on: "table" }); }
    if (k === "flat") S.view = "flat";
    if (k === "modes") S.pop = "modes";
    if (k === "atlas") S.space = "atlas";
    if (k.startsWith("rail-")) S.rail = k.slice(5);
    if (k === "float") { S.docks.left = []; S.floats.push({ tabs: ["layers"], on: "layers", x: 380, y: 420, w: 300, h: 380 }); }
    if (k === "split") { S.docks.left = []; S.docks.right.splice(1, 0, { tabs: ["layers"], on: "layers" }); }
  }
  render();
});
