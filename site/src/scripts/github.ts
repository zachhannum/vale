/** Reads the project "Vale roadmap" from the public API of GitHub. GitHub
    gives the items without a login only if an organization owns the project. */

export const PROJECT = 'https://github.com/orgs/vale-atlas/projects/1';
const API = 'https://api.github.com/orgs/vale-atlas/projectsV2/1';
/** The page leaves out the issues with this label. */
const INTERNAL = 'internal';
/** The labels that only ask for a manual test, and the label `beta`. The
    milestone "Beta" decides which issues are in the beta. */
const HIDDEN = ['ipad-test', 'iphone-test', 'android-test', 'beta'];
const BETA = { name: 'beta', color: '0e8a16' };

export interface Tag {
  name: string;
  /** Six hex digits. */
  color: string;
}

export interface Item {
  id: number;
  title: string;
  url: string;
  status: string;
  topic: string;
  /** The issue closed, but nobody did the work. */
  dropped: boolean;
  tags: Tag[];
  /** HTML that GitHub made from the text of the issue. */
  body: string;
}
export interface Board {
  statuses: string[];
  topics: string[];
  items: Item[];
}

interface Field {
  id: number;
  name: string;
  options?: { name: { raw: string } }[];
}
interface Entry {
  archived_at: string | null;
  content_type: string;
  content: {
    number: number;
    title: string;
    html_url: string;
    state: string;
    state_reason: string | null;
    body_html: string | null;
    labels: Tag[];
    milestone: { title: string } | null;
  } | null;
  fields: { name: string; value: { name: { raw: string } } | null }[];
}

async function get<T>(url: string): Promise<{ data: T; next?: string }> {
  const response = await fetch(url, { headers: { accept: 'application/vnd.github.html+json' } });
  if (!response.ok) throw new Error(`GitHub: ${response.status}`);
  const next = response.headers.get('link')?.match(/<([^>]+)>; rel="next"/)?.[1];
  return { data: (await response.json()) as T, next };
}

/** Uses one request for the fields and one for each 100 items. GitHub allows
    60 requests in an hour for each address. */
export async function readBoard(): Promise<Board> {
  const { data: fields } = await get<Field[]>(`${API}/fields`);
  const field = (name: string) => {
    const found = fields.find((f) => f.name === name);
    if (!found?.options) throw new Error(`the project has no field ${name}`);
    return { id: found.id, options: found.options.map((option) => option.name.raw) };
  };
  const status = field('Status');
  const topic = field('Topic');

  const items: Item[] = [];
  let url: string | undefined = `${API}/items?per_page=100&fields=${status.id},${topic.id}`;
  while (url) {
    const page: { data: Entry[]; next?: string } = await get<Entry[]>(url);
    for (const { archived_at, content_type, content, fields } of page.data) {
      const value = (name: string) => fields.find((f) => f.name === name)?.value?.name.raw;
      const itemStatus = value('Status');
      if (archived_at || content_type !== 'Issue' || !content || !itemStatus) continue;
      if (content.labels.some((label) => label.name === INTERNAL)) continue;
      items.push({
        id: content.number,
        title: content.title,
        url: content.html_url,
        status: itemStatus,
        topic: value('Topic') ?? 'Other',
        dropped: content.state === 'closed' && content.state_reason !== 'completed',
        tags: [
          ...(content.milestone?.title === 'Beta' ? [BETA] : []),
          ...content.labels.filter(({ name }) => !HIDDEN.includes(name)).map(({ name, color }) => ({ name, color })),
        ],
        body: content.body_html ?? '',
      });
    }
    url = page.next;
  }
  const topics = items.some((item) => item.topic === 'Other') ? [...topic.options, 'Other'] : topic.options;
  return { statuses: status.options, topics, items };
}
