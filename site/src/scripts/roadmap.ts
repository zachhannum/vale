/** The roadmap board. It draws the project of GitHub, and it reads the project
    again every few minutes. The address holds the filters and the open item,
    so each view has a link. */
import { PROJECT, readBoard, type Board, type Item, type Tag } from './github';

const $ = <T extends Element = HTMLElement>(selector: string, root: ParentNode = document) => root.querySelector<T>(selector)!;
const $$ = <T extends Element = HTMLElement>(selector: string, root: ParentNode = document) => [...root.querySelectorAll<T>(selector)];

/** One read uses 3 of the 60 requests that GitHub allows in an hour. All the
    tabs share one stored board, so a visitor uses at most 36. */
const MAX_AGE = 5 * 60_000;
const CACHE = 'vale-roadmap-3';

const view = $('#board');
const columns = $('.columns');
const lanes = $('.lanes');
const message = $('.none');
const panel = $<HTMLDialogElement>('#panel');
const search = $<HTMLInputElement>('input[name=q]');
const topic = $<HTMLSelectElement>('select[name=topic]');
const tag = $<HTMLSelectElement>('select[name=tag]');
const phone = matchMedia('(max-width: 900px)');

let board: Board = { statuses: [], topics: [], items: [] };
let version = '';
let readAt = 0;
let reading = false;
const texts = new Map<number, string>();
const folded = new Set<string>();
const state = { q: '', topic: '', tag: '', item: 0 };
/** The status that a phone shows. */
let tab = '';
/** The item that the panel shows, to keep its scroll position. */
let shown = '';
/** The script added a history entry for the open panel. */
let pushed = false;

function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...children: (Node | string)[]) {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
}

function readAddress() {
  const params = new URLSearchParams(location.search);
  state.q = params.get('q') ?? '';
  state.topic = params.get('topic') ?? '';
  state.tag = params.get('tag') ?? '';
  state.item = Number(params.get('item')) || 0;
}

function address() {
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(state)) if (value) params.set(key, String(value));
  const query = params.toString();
  return location.pathname + (query && `?${query}`);
}

const find = (id: number) => board.items.find((item) => item.id === id);
const card = (id: number) => lanes.querySelector<HTMLElement>(`[data-item="${id}"]`);

function matches(item: Item) {
  return (
    (!state.topic || item.topic === state.topic) &&
    (!state.tag || item.tags.some(({ name }) => name === state.tag)) &&
    state.q.toLowerCase().split(/\s+/).every((word) => texts.get(item.id)!.includes(word))
  );
}

function chip<K extends 'span' | 'button'>(kind: K, { name, color }: Tag) {
  const node = el(kind, { className: 'tag', textContent: name } as Partial<HTMLElementTagNameMap[K]>);
  node.style.setProperty('--tag', `#${color}`);
  return node;
}

function options(select: HTMLSelectElement, entries: [value: string, text: string][], value: string) {
  select.replaceChildren(select.options[0]!, ...entries.map(([value, text]) => el('option', { value, textContent: text })));
  select.value = value;
}

function draw() {
  const focus = document.activeElement?.closest<HTMLElement>('[data-item], [data-fold], [data-tab]')?.dataset;
  const items = board.items.filter(matches);
  const count = (n: number) => el('span', { className: 'n', textContent: String(n) });
  if (!board.statuses.includes(tab)) tab = board.statuses[0] ?? '';

  options(topic, board.topics.map((name) => [name, name]), state.topic);
  const tags = [...new Set(board.items.flatMap((item) => item.tags.map(({ name }) => name)))].sort();
  options(tag, tags.map((name) => [name, name]), state.tag);
  if (search.value !== state.q) search.value = state.q;

  view.style.setProperty('--count', String(board.statuses.length));
  columns.replaceChildren(
    ...board.statuses.map((status) => {
      const button = el('button', { type: 'button' }, status, ' ', count(items.filter((item) => item.status === status).length));
      button.dataset.tab = status;
      button.setAttribute('aria-pressed', String(status === tab));
      return button;
    }),
  );

  lanes.replaceChildren(
    ...board.topics.flatMap((name) => {
      const own = items.filter((item) => item.topic === name);
      if (own.length === 0) return [];
      const open = !folded.has(name);
      const button = el('button', { type: 'button' }, el('i'), name, ' ', count(own.length));
      button.dataset.fold = name;
      button.setAttribute('aria-expanded', String(open));
      const cells = board.statuses.map((status) => {
        const list = el(
          'ul',
          { className: status === tab ? 'current' : '' },
          ...own
            .filter((item) => item.status === status)
            .map((item) => {
              const link = el('a', { className: 'card', href: item.url }, el('span', { textContent: item.title }));
              if (item.dropped) link.append(el('small', { textContent: 'Not planned' }));
              if (item.tags.length) link.append(el('span', { className: 'tags' }, ...item.tags.map((tag) => chip('span', tag))));
              link.dataset.item = String(item.id);
              if (item.id === state.item) link.setAttribute('aria-current', 'true');
              return el('li', {}, link);
            }),
        );
        list.setAttribute('aria-label', status);
        return list;
      });
      const lane = el('section', { className: 'lane' }, el('h2', {}, button), el('div', { className: 'cells', hidden: !open }, ...cells));
      lane.classList.toggle('blank', !own.some((item) => item.status === tab));
      return [lane];
    }),
  );
  for (const part of [columns, lanes]) part.removeAttribute('aria-hidden');
  message.classList.remove('loading');
  message.textContent = 'No results';
  message.hidden = items.length > 0;

  if (focus) {
    const [key, value] = Object.entries(focus)[0]!;
    view.querySelector<HTMLElement>(`[data-${key}="${CSS.escape(value!)}"]`)?.focus({ preventScroll: true });
  }
}

/** The items in the order of the screen. */
const order = () => $$('.card', lanes).filter((link) => !link.closest('[hidden]')).map((link) => Number(link.dataset.item));

function show() {
  for (const link of $$('.card', lanes)) {
    if (Number(link.dataset.item) === state.item) link.setAttribute('aria-current', 'true');
    else link.removeAttribute('aria-current');
  }
  const item = find(state.item);
  document.body.classList.toggle('open', item !== undefined);
  if (!item) {
    shown = '';
    if (panel.open) panel.close();
    return;
  }

  const key = JSON.stringify(item);
  if (key !== shown) {
    const same = shown !== '' && (JSON.parse(shown) as Item).id === item.id;
    shown = key;
    $('.panel-status').textContent = `${item.status}${item.dropped ? ', not planned' : ''} / ${item.topic}`;
    $('#panel-title').textContent = item.title;
    $('.panel-tags').replaceChildren(
      ...item.tags.map((tag) => {
        const button = chip('button', tag);
        button.type = 'button';
        button.dataset.tag = tag.name;
        return button;
      }),
    );
    $('.panel-tags').hidden = item.tags.length === 0;
    // GitHub makes this HTML and removes scripts from it.
    $('.issue').innerHTML = item.body;
    const github = $<HTMLAnchorElement>('[data-github]');
    github.href = item.url;
    github.textContent = `GitHub #${item.id}`;
    $('[data-copy]').textContent = 'Copy link';
    if (!same) $('.panel-body').scrollTop = 0;
  }
  const ids = order();
  const at = ids.indexOf(item.id);
  for (const button of $$<HTMLButtonElement>('[data-step]')) button.disabled = ids[at + Number(button.dataset.step)] === undefined;

  if (!panel.open) {
    if (phone.matches) panel.showModal();
    else {
      // The panel is beside the board, so the focus stays on the card.
      panel.show();
      card(item.id)?.focus({ preventScroll: true });
    }
  }
}

function set(change: Partial<typeof state>) {
  Object.assign(state, change);
  history.replaceState(null, '', address());
  draw();
  show();
}

function open(id: number) {
  const first = state.item === 0;
  state.item = id;
  if (first) {
    history.pushState(null, '', address());
    pushed = true;
  } else history.replaceState(null, '', address());
  reveal();
  show();
}

/** Shows the lane and the tab of the open item. */
function reveal() {
  const item = find(state.item);
  if (!item || (item.status === tab && !folded.has(item.topic))) return;
  tab = item.status;
  folded.delete(item.topic);
  draw();
}

function close() {
  const last = state.item;
  if (!last) return;
  state.item = 0;
  if (pushed) {
    // Back removes the entry of the panel. The filters can be newer than
    // the entry below it, so that entry gets the current address.
    pushed = false;
    const target = address();
    addEventListener('popstate', () => history.replaceState(null, '', target), { once: true });
    history.back();
  } else history.replaceState(null, '', address());
  show();
  card(last)?.focus({ preventScroll: true });
}

function step(by: number) {
  const ids = order();
  const at = ids.indexOf(state.item);
  const id = at < 0 ? ids[0] : ids[at + by];
  if (id === undefined) return;
  open(id);
  if (!phone.matches) card(id)?.focus({ preventScroll: true });
  card(id)?.scrollIntoView({ block: 'nearest' });
}

function use(next: Board) {
  const text = JSON.stringify(next);
  if (text === version) return;
  const first = version === '';
  version = text;
  board = next;
  texts.clear();
  for (const item of board.items) {
    const body = new DOMParser().parseFromString(item.body, 'text/html').body.textContent;
    texts.set(item.id, `${item.title} ${item.topic} ${item.tags.map(({ name }) => name).join(' ')} #${item.id} ${body}`.toLowerCase());
  }
  if (first) tab = find(state.item)?.status ?? '';
  draw();
  show();
  if (first && state.item) card(state.item)?.scrollIntoView({ block: 'center', behavior: 'instant' });
}

/** Shows the stored board, which can come from another tab. */
function restore() {
  try {
    const last = JSON.parse(localStorage.getItem(CACHE) ?? 'null') as { at: number; board: Board } | null;
    if (!last || last.at <= readAt) return;
    use(last.board);
    readAt = last.at;
  } catch {
    localStorage.removeItem(CACHE);
  }
}

/** Reads GitHub only if the stored board is too old. */
async function load() {
  restore();
  if (reading || document.hidden || Date.now() - readAt < MAX_AGE) return;
  reading = true;
  try {
    const next = await readBoard();
    readAt = Date.now();
    use(next);
    try {
      localStorage.setItem(CACHE, JSON.stringify({ at: readAt, board: next }));
    } catch {
      // The storage can be full or off. The page works without it.
    }
  } catch (error) {
    console.warn(error);
    // The next try is after the same wait.
    readAt = Date.now();
    // A board on the screen stays there until the next read.
    if (version) return;
    columns.replaceChildren();
    lanes.replaceChildren();
    message.classList.remove('loading');
    message.replaceChildren(el('a', { href: PROJECT, textContent: 'Roadmap on GitHub' }));
  } finally {
    reading = false;
  }
}

const plain = (event: MouseEvent) => !(event.metaKey || event.ctrlKey || event.shiftKey || event.altKey);

view.addEventListener('click', (event) => {
  const target = event.target as Element;
  const link = target.closest<HTMLElement>('.card');
  const button = target.closest<HTMLElement>('button');
  if (link && plain(event)) {
    event.preventDefault();
    const id = Number(link.dataset.item);
    if (id === state.item) close();
    else open(id);
  } else if (button?.dataset.tab) {
    tab = button.dataset.tab;
    draw();
  } else if (button?.dataset.fold) {
    const name = button.dataset.fold;
    if (!folded.delete(name)) folded.add(name);
    draw();
  }
});
search.addEventListener('input', () => set({ q: search.value }));
topic.addEventListener('change', () => set({ topic: topic.value }));
tag.addEventListener('change', () => set({ tag: tag.value }));
$('#tools').addEventListener('submit', (event) => event.preventDefault());

panel.addEventListener('click', async (event) => {
  // A click on the dialog itself is a click on its backdrop.
  if (event.target === panel && phone.matches) return close();
  const target = event.target as Element;
  const link = target.closest<HTMLAnchorElement>('.issue a');
  const id = Number(link?.href.match(/^https:\/\/github\.com\/zachhannum\/vale\/issues\/(\d+)$/)?.[1]);
  if (id && find(id) && plain(event)) {
    event.preventDefault();
    return open(id);
  }
  const button = target.closest<HTMLElement>('button');
  if (!button) return;
  if (button.dataset.tag) set({ tag: button.dataset.tag, ...(phone.matches && { item: 0 }) });
  else if (button.dataset.step) step(Number(button.dataset.step));
  else if ('close' in button.dataset) close();
  else if ('copy' in button.dataset) {
    const url = new URL(`?item=${state.item}`, location.origin + location.pathname).href;
    try {
      await navigator.clipboard.writeText(url);
      button.textContent = 'Copied';
    } catch {
      // The clipboard needs HTTPS.
      prompt('Copy this link', url);
    }
  }
});
panel.addEventListener('cancel', (event) => {
  event.preventDefault();
  close();
});

addEventListener('keydown', (event) => {
  if (event.metaKey || event.ctrlKey || event.altKey) return;
  const typing = event.target instanceof HTMLInputElement || event.target instanceof HTMLSelectElement;
  if (event.key === 'Escape') {
    // A modal dialog sends its own "cancel" event.
    if (state.item && !phone.matches) close();
    else if (typing && !state.item) set({ q: '' });
  } else if (typing || (event.target as Element).closest?.('.panel-body')) return;
  else if (event.key === '/') {
    event.preventDefault();
    search.focus();
  } else if (state.item && (event.key === 'ArrowDown' || event.key === 'ArrowRight')) {
    event.preventDefault();
    step(1);
  } else if (state.item && (event.key === 'ArrowUp' || event.key === 'ArrowLeft')) {
    event.preventDefault();
    step(-1);
  }
});
addEventListener('popstate', () => {
  readAddress();
  pushed = false;
  draw();
  show();
});
// The panel is modal only on a phone, so a new width opens it again.
phone.addEventListener('change', () => {
  if (panel.open) panel.close();
  show();
});
setInterval(load, 30_000);
document.addEventListener('visibilitychange', load);
addEventListener('storage', (event) => {
  if (event.key === CACHE) restore();
});

readAddress();
load();
