/* The parts of the window that each screen shares. */
const OS = new URLSearchParams(location.search).get("os") || "mac";

function titlebar(space, right = "") {
  const left = OS === "mac" ? `<div class="lights"><i></i><i></i><i></i></div>`
    : `<svg class="appmark" viewBox="0 0 18 18"><circle cx="9" cy="9" r="7.4" fill="none" stroke="#7fb3ff" stroke-width="1.4"/><path d="M3.2 11.5c2-1.6 3.6-4.6 5.8-4.6s3.4 2.6 5.8 3.4" fill="none" stroke="#7fb3ff" stroke-width="1.4" stroke-linecap="round"/></svg>
       <div class="menus">${["File", "Edit", "View", "Layer", "Select", "Tools", "Window", "Help"].map(m => `<span>${m}</span>`).join("")}</div><div class="tsep"></div>`;
  const ctl = OS === "win" ? `<div class="winctl"><span>${ic("min")}</span><span>${ic("max")}</span><span>${ic("close")}</span></div>`
    : OS === "linux" ? `<div class="winctl gnome"><span>${ic("min", "sm")}</span><span>${ic("max", "sm")}</span><span>${ic("close", "sm")}</span></div>` : "";
  return `<div class="titlebar">${left}
    <div class="doc"><b>Aldmere</b><span class="state">Saved</span></div>
    <div class="spaces"><span class="${space === "world" ? "on" : ""}">${ic("globe")}World</span><span class="${space === "atlas" ? "on" : ""}">${ic("atlas")}Atlas</span></div>
    <div class="grow"></div>
    ${right}
    <span class="tbtn">${ic("undo")}</span><span class="tbtn">${ic("redo")}</span>
    <div class="tsep"></div>
    <span class="tbtn wide">${ic("export")}<span>Export</span></span>
    <div class="tsep"></div>
    <span class="tbtn">${ic("panelB")}</span><span class="tbtn on">${ic("panelR")}</span>
    ${ctl}${OS === "mac" ? '<div style="width:8px"></div>' : ""}
  </div>`;
}

function rail(tools, on) {
  return `<div class="rail">${tools.map(t => t === "-" ? "<hr>" :
    `<span class="tool${t[0] === on ? " on" : ""}${t[1] ? " more" : ""}">${ic(t[0])}</span>`).join("")}</div>`;
}
const WORLD_TOOLS = [["hand"], "-", ["sculpt", 1], ["terrain", 1], "-", ["line"], ["polygon", 1], ["point"], "-", ["select"], ["vertex"], ["split"], "-", ["measure"]];

function num(k, v, u = "", pct = 50, w = 0, cls = "") {
  return `<span class="num ${cls}" style="--v:${pct}%;${w ? `width:${w}px` : ""}"><span class="k">${k}</span><span class="v">${v}</span>${u ? `<span class="u">${u}</span>` : ""}</span>`;
}
function seg(items, on, cls = "") {
  return `<span class="seg ${cls}">${items.map((t, i) => `<span class="${i === on ? "on" : ""}">${t}</span>`).join("")}</span>`;
}
function drop(text, cls = "") { return `<span class="drop ${cls}">${text}<span class="cv">${ic("down", "sm")}</span></span>`; }
function prow(label, ctl) { return `<div class="prow"><label>${label}</label><div>${ctl}</div></div>`; }
function sec(title, body, opts = {}) {
  const open = opts.closed ? "right" : "down";
  return `<div class="sec"><h3><span class="cv">${ic(open, "sm")}</span>${title}<span class="r">${opts.right || ""}</span></h3>${opts.closed ? "" : `<div class="body">${body}</div>`}</div>`;
}

/* The layers of the sample world, Aldmere, from the top of the draw order. */
const FLAT = "assets/world-flat.png";
function thumb(filter = "", pos = "40% 45%") {
  return `<span class="thumb" style="background-image:url(${FLAT});background-size:420%;background-position:${pos};filter:${filter}"></span>`;
}
const SYM = {
  pts: c => `<svg width="26" height="18"><circle cx="13" cy="9" r="3.2" fill="${c}" stroke="#111" stroke-width="1"/></svg>`,
  lines: (c, w = 1.6, dash = "") => `<svg width="26" height="18"><path d="M3 12c5-7 9 2 20-6" fill="none" stroke="${c}" stroke-width="${w}" ${dash ? `stroke-dasharray="${dash}"` : ""} stroke-linecap="round"/></svg>`,
  poly: c => `<svg width="26" height="18"><rect x="5" y="3.5" width="16" height="11" rx="1.5" fill="${c}" fill-opacity=".45" stroke="${c}" stroke-width="1.2"/></svg>`,
};
function layerRows(sel = "Height", shown = []) {
  const L = [
    ["Cities", SYM.pts("#efe6cf"), "48"],
    ["Roads", SYM.lines("#c98b67", 1.3), "212", 1],
    ["Rivers", SYM.lines("#5f9fd0", 1.8), "96"],
    ["Borders", SYM.lines("#c7b9e6", 1.2, "3 2"), "31"],
    ["Realms", SYM.poly("#c4a66e"), "14", 1],
    ["Coast sketch", thumb("grayscale(1) contrast(1.6) brightness(1.2)", "30% 40%"), "", 1],
    ["Rainfall", thumb("grayscale(1) sepia(1) hue-rotate(170deg) saturate(2.4)", "60% 50%"), "", 1],
    ["Height", thumb("", "36% 42%"), ""],
  ];
  return L.map(([n, s, m, off]) => (off = off && !shown.includes(n), `<div class="lrow${n === sel ? " sel" : ""}${off ? " off" : ""}">
    <span class="eye${off ? " off" : ""}">${ic(off ? "eyeoff" : "eye")}</span>
    <span class="${s.startsWith("<svg") ? "sym" : ""}" style="display:contents">${s.startsWith("<svg") ? `<span class="sym">${s}</span>` : s}</span>
    <span class="nm">${n}</span><span class="meta">${m}</span></div>`)).join("");
}

function statusbar(items) {
  return `<div class="status">${items.map(x => typeof x === "string" ? `<span>${x}</span>` : `<span class="${x[1] || ""}">${x[0]}</span>`).join("")}</div>`;
}

function compass(rot = -18) {
  return `<div class="compass"><svg width="52" height="52" viewBox="0 0 52 52" style="transform:rotate(${rot}deg)">
    <g stroke="#5d6066" stroke-width="1">${Array.from({ length: 24 }, (_, i) => { const a = i * 15 * Math.PI / 180, r1 = i % 6 ? 21 : 19, r2 = 23; return `<line x1="${26 + r1 * Math.sin(a)}" y1="${26 - r1 * Math.cos(a)}" x2="${26 + r2 * Math.sin(a)}" y2="${26 - r2 * Math.cos(a)}"/>`; }).join("")}</g>
    <path d="M26 9l4 17h-8z" fill="#e05a4c"/><path d="M26 43l4-17h-8z" fill="#7b7e84"/>
    <text x="26" y="7.5" fill="#e3e4e6" font-size="7" font-family="Plex" font-weight="600" text-anchor="middle" transform="rotate(${-rot} 26 5)">N</text></svg></div>`;
}
function scaleBar(label, ticks) {
  return `<div class="bar"><i></i><i></i><i></i><i></i></div><div class="ticks">${ticks.map(t => `<span>${t}</span>`).join("")}</div>`;
}
