// Gives each `.glass` element a lens in Chromium, the one engine that
// applies an SVG filter to the backdrop. The rim is a quarter circle with
// the radius of the corners. It bends the picture toward the edge, so the
// middle of the card looks magnified, and each color channel bends by a
// slightly different amount.

const SVG_NS = 'http://www.w3.org/2000/svg';
const REFRACTION = 26;
const FRINGE = 0.06;

function supported(): boolean {
  const brands = (navigator as Navigator & { userAgentData?: { brands: { brand: string }[] } })
    .userAgentData?.brands;
  return !!brands?.some((b) => b.brand === 'Chromium');
}

// The red and the green channel hold the offset in x and in y, from 0 to
// 255 for -1 to 1 of the scale of the displacement.
function lensMap(w: number, h: number, r: number): string {
  const canvas = document.createElement('canvas');
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext('2d');
  if (!ctx) return '';
  const img = ctx.createImageData(w, h);
  const rim = Math.max(1, Math.min(r, w / 2, h / 2));
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      // The nearest point of the inner rectangle of the corner centers.
      const cx = Math.min(Math.max(x + 0.5, rim), w - rim);
      const cy = Math.min(Math.max(y + 0.5, rim), h - rim);
      let dx = x + 0.5 - cx;
      let dy = y + 0.5 - cy;
      const dist = Math.hypot(dx, dy);
      // The depth into the rim, from 0 at its inner line to 1 at the edge.
      const t = Math.min(dist / rim, 1);
      if (dist > 0) {
        dx /= dist;
        dy /= dist;
      }
      // The slope of a quarter circle grows steeply toward the edge.
      const bend = t <= 0 ? 0 : 1 - Math.sqrt(1 - t * t);
      const i = (y * w + x) * 4;
      img.data[i] = 128 + 127 * dx * bend;
      img.data[i + 1] = 128 + 127 * dy * bend;
      img.data[i + 2] = 128;
      img.data[i + 3] = 255;
    }
  }
  ctx.putImageData(img, 0, 0);
  return canvas.toDataURL();
}

// A color matrix that keeps one channel and the alpha.
function channel(index: number): string {
  const rows = [0, 1, 2].map((c) => [0, 1, 2, 3, 4].map((k) => (k === c && c === index ? 1 : 0)).join(' '));
  return `${rows.join(' ')} 0 0 0 1 0`;
}

function el<K extends string>(name: K, attrs: Record<string, string | number>): SVGElement {
  const node = document.createElementNS(SVG_NS, name);
  for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, String(v));
  return node;
}

let defs: SVGDefsElement | null = null;
function container(): SVGDefsElement {
  if (defs) return defs;
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('aria-hidden', 'true');
  svg.style.cssText = 'position:absolute;width:0;height:0;overflow:hidden';
  defs = document.createElementNS(SVG_NS, 'defs');
  svg.appendChild(defs);
  document.body.appendChild(svg);
  return defs;
}

let count = 0;
function lens(card: HTMLElement) {
  const id = card.dataset.lens ?? `glass-lens-${count++}`;
  card.dataset.lens = id;
  const { width, height } = card.getBoundingClientRect();
  const w = Math.round(width);
  const h = Math.round(height);
  if (w < 4 || h < 4) return;
  const radius = Math.min(parseFloat(getComputedStyle(card).borderTopLeftRadius) || 28, h / 2, w / 2);

  document.getElementById(id)?.remove();
  const filter = el('filter', {
    id,
    x: 0,
    y: 0,
    width: w,
    height: h,
    filterUnits: 'userSpaceOnUse',
    primitiveUnits: 'userSpaceOnUse',
    'color-interpolation-filters': 'sRGB',
  });
  filter.append(
    el('feGaussianBlur', { in: 'SourceGraphic', stdDeviation: 3, result: 'blur' }),
    el('feImage', { href: lensMap(w, h, radius), x: 0, y: 0, width: w, height: h, result: 'map' }),
  );
  const scales = [REFRACTION * (1 + FRINGE), REFRACTION, REFRACTION * (1 - FRINGE)];
  scales.forEach((scale, c) => {
    filter.append(
      el('feDisplacementMap', {
        in: 'blur',
        in2: 'map',
        scale,
        xChannelSelector: 'R',
        yChannelSelector: 'G',
        result: `d${c}`,
      }),
      el('feColorMatrix', { in: `d${c}`, type: 'matrix', values: channel(c), result: `c${c}` }),
    );
  });
  filter.append(
    el('feComposite', { in: 'c0', in2: 'c1', operator: 'arithmetic', k2: 1, k3: 1, result: 'rg' }),
    el('feComposite', { in: 'rg', in2: 'c2', operator: 'arithmetic', k2: 1, k3: 1, result: 'rgb' }),
  );
  // The tone band of the app: each value v becomes 0.16 + 0.19 v, brighter
  // here so the picture still shows through on a page.
  const tone = el('feComponentTransfer', { in: 'rgb' });
  for (const f of ['feFuncR', 'feFuncG', 'feFuncB']) {
    tone.append(el(f, { type: 'linear', slope: 0.34, intercept: 0.1 }));
  }
  filter.append(tone);
  container().appendChild(filter);
  card.style.setProperty('--glass-filter', `url(#${id})`);
}

export function initGlass() {
  if (!supported()) return;
  const cards = document.querySelectorAll<HTMLElement>('.glass');
  const observer = new ResizeObserver((entries) => {
    for (const entry of entries) lens(entry.target as HTMLElement);
  });
  cards.forEach((card) => observer.observe(card));
}
