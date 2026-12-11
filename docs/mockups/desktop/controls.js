/* The controls of the toolkit. Each function returns HTML. */

// A ruler slider: a scale of fine ticks. The ticks up to the value are lit, and a needle marks the value.
function rule(label, v, val, opts = {}) {
  const n = 60, ticks = [];
  for (let i = 0; i <= n; i++) {
    const x = i / n * 100, major = i % 30 === 0, mid = i % 6 === 0;
    ticks.push(`<i class="${x <= v ? "lit" : ""}${major ? " M" : mid ? " m" : ""}" style="left:${x}%"></i>`);
  }
  return `<div class="rule${opts.hot ? " hot" : ""}"><div class="rt"><span>${label}</span><span class="rv">${val}</span></div>
    <div class="rs">${ticks.join("")}<b class="needle" style="left:${v}%"></b>${opts.zero != null ? `<u style="left:${opts.zero}%"></u>` : ""}</div></div>`;
}

// The footprint of the brush: the size is the circle, and the hardness is its soft edge. Drag the edge for the size, and the inner ring for the hardness.
function footprint(sizePct, hard, sizeVal, hardVal) {
  const r = 8 + sizePct * .26, inner = r * hard;
  return `<div class="foot"><div class="fp">
      <svg width="78" height="78" viewBox="0 0 78 78"><defs><radialGradient id="fpg"><stop offset="${hard * 100}%" stop-color="var(--fp)" stop-opacity=".9"/><stop offset="100%" stop-color="var(--fp)" stop-opacity="0"/></radialGradient></defs>
      <circle cx="39" cy="39" r="${r}" fill="url(#fpg)"/><circle cx="39" cy="39" r="${r}" fill="none" stroke="var(--t1)" stroke-width="1"/>
      <circle cx="39" cy="39" r="${inner}" fill="none" stroke="var(--t1)" stroke-width=".8" stroke-dasharray="2 2" opacity=".7"/>
      <circle cx="${39 + r * .7071}" cy="${39 - r * .7071}" r="3" fill="var(--knob)" stroke="rgba(0,0,0,.4)"/></svg></div>
    <div class="fv"><div><span class="t3">Size</span><b class="mono">${sizeVal}</b></div><div><span class="t3">Hardness</span><b class="mono">${hardVal}</b></div></div></div>`;
}

// A bank of vertical faders, for the settings that shape the character of a mode.
function faders(items) {
  return `<div class="faders">${items.map(([label, v, val]) => `<div class="fd"><span class="fv mono">${val}</span>
    <div class="ft">${[0, 25, 50, 75, 100].map(t => `<i style="bottom:${t}%"></i>`).join("")}<b style="height:${v}%"></b><em style="bottom:${v}%"></em></div>
    <span class="fl">${label}</span></div>`).join("")}</div>`;
}

// An elevation range: the floor and the ceiling as brackets on the height ramp. The heights outside are hatched.
function elevRange(ramp, lo, hi, loVal, hiVal) {
  return `<div class="erange"><div class="er" style="background:${ramp}">
      ${lo != null ? `<span class="hatch" style="left:0;width:${lo}%"></span>` : ""}<span class="hatch" style="left:${hi}%;right:0"></span>
      ${lo != null ? `<span class="brk l" style="left:${lo}%"></span>` : ""}<span class="brk r" style="left:${hi}%"></span></div>
    <div class="erv mono">${lo != null ? `<span style="position:absolute;left:${lo}%">${loVal}</span>` : ""}<span style="position:absolute;left:${hi}%;transform:translateX(-100%)">${hiVal}</span></div></div>`;
}

// A direction dial with a needle.
function dial(deg, val) {
  const t = [];
  for (let i = 0; i < 36; i++) { const a = i * 10 * Math.PI / 180, r1 = i % 9 === 0 ? 17 : 19.5; t.push(`<line x1="${24 + r1 * Math.sin(a)}" y1="${24 - r1 * Math.cos(a)}" x2="${24 + 22 * Math.sin(a)}" y2="${24 - 22 * Math.cos(a)}"/>`); }
  const a = deg * Math.PI / 180;
  return `<div class="dial"><svg width="48" height="48" viewBox="0 0 48 48"><g stroke="var(--t4)" stroke-width="1">${t.join("")}</g>
    <line x1="24" y1="24" x2="${24 + 14 * Math.sin(a)}" y2="${24 - 14 * Math.cos(a)}" stroke="var(--t1)" stroke-width="1.6" stroke-linecap="round"/>
    <circle cx="24" cy="24" r="2.2" fill="var(--t1)"/><text x="24" y="10.5" font-size="6.5" text-anchor="middle" fill="var(--t3)" font-family="Inst" font-weight="600">N</text></svg>
    <div><span class="t3">Wind</span><b class="mono">${val}</b></div></div>`;
}
