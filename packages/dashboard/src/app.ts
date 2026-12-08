type Branch = {name: string; id: string; parent: string | null; source_snapshot: string | null; generation: string};
type Snapshot = {name: string; id: string; branch: string; created: number; consistency: string; files: number; bytes: number};
type Operation = {id: string; kind: string; target: string; status: string; started: number};
type Status = {
  project: {name: string; id: string}; active: string; branches: Branch[]; archivedBranches: Branch[] | null; snapshots: Snapshot[];
  operations: Operation[]; storage: {objects: number; stored_bytes: number};
};
type View = 'overview' | 'branches' | 'snapshots' | 'operations' | 'storage';
type RecordValue = Record<string, unknown>;

const headings: Record<View, [string, string]> = {
  overview: ['Workspace overview', 'Branch ancestry, checkpoints, and storage for this project.'],
  branches: ['Branch explorer', 'Inspect live ancestry, archived branches, and their stored generations.'],
  snapshots: ['Snapshot timeline', 'Inspect recorded checkpoints, their sizes, and reported consistency.'],
  operations: ['Operation journal', 'Review recorded actions, including unfinished or failed operations.'],
  storage: ['Object storage', 'Inspect the on-disk size and object count reported by the local store.'],
};

const number = new Intl.NumberFormat(undefined);
const timestamp = new Intl.DateTimeFormat(undefined, {dateStyle: 'medium', timeStyle: 'short'});
const pretty = (s: string) => s.replaceAll('_', ' ').replaceAll('-', ' ');
const short = (s: string) => s.length > 15 ? s.slice(0, 12) + '…' : s;
const qs = <T extends HTMLElement>(selector: string) => {
  const node = document.querySelector<T>(selector);
  if (!node) throw new Error('Missing dashboard element: ' + selector);
  return node;
};
function el<K extends keyof HTMLElementTagNameMap>(tag: K, cls = '', text = ''): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text) node.textContent = text;
  return node;
}
function obj(x: unknown): RecordValue {
  if (x === null || typeof x !== 'object' || Array.isArray(x)) throw new Error('Invalid status data');
  return x as RecordValue;
}
function string(x: unknown): string {
  if (typeof x !== 'string') throw new Error('Invalid status data');
  return x;
}
function nullable(x: unknown): string | null { return x == null ? null : string(x); }
function count(x: unknown): number {
  if (typeof x !== 'number' || !Number.isSafeInteger(x) || x < 0) throw new Error('Invalid status data');
  return x;
}
function arr(x: unknown): RecordValue[] {
  if (!Array.isArray(x)) throw new Error('Invalid status data');
  return x.map(obj);
}
function branchRecords(value: unknown): Branch[] {
  return arr(value).map(r => ({
    name: string(r.name), id: string(r.id), parent: nullable(r.parent),
    source_snapshot: nullable(r.source_snapshot), generation: string(r.generation),
  }));
}
function decode(raw: string): Status {
  const data = obj(JSON.parse(raw));
  const project = obj(data.project);
  const storage = obj(data.storage);
  return {
    project: {name: string(project.name), id: string(project.id)},
    active: string(data.active),
    branches: branchRecords(data.branches),
    archivedBranches: data.archived_branches === undefined ? null : branchRecords(data.archived_branches),
    snapshots: arr(data.snapshots).map(r => ({
      name: string(r.name), id: string(r.id), branch: string(r.branch), created: count(r.created),
      consistency: string(r.consistency), files: count(r.files), bytes: count(r.bytes),
    })),
    operations: arr(data.operations).map(r => ({
      id: string(r.id), kind: string(r.kind), target: string(r.target), status: string(r.status), started: count(r.started),
    })),
    storage: {objects: count(storage.objects), stored_bytes: count(storage.stored_bytes)},
  };
}
function bytes(n: number): string {
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB', 'PiB'];
  const unit = n < 1024 ? 0 : Math.min(units.length - 1, Math.floor(Math.log(n) / Math.log(1024)));
  return new Intl.NumberFormat(undefined, {maximumFractionDigits: unit === 0 ? 0 : 1}).format(n / 1024 ** unit) + ' ' + units[unit];
}
function time(epoch: number): HTMLTimeElement {
  const n = el('time');
  const date = new Date(epoch > 100_000_000_000 ? epoch : epoch * 1000);
  if (!Number.isNaN(date.getTime())) {
    n.dateTime = date.toISOString();
    n.textContent = timestamp.format(date);
  } else {
    n.textContent = 'Unknown time';
  }
  return n;
}
function badge(label: string, state = '') { return el('span', 'badge' + (state ? ' ' + state : ''), label); }
function panel(title: string, description: string, body: HTMLElement): HTMLElement {
  const team = el('section', 'panel');
  const header = el('div', 'panel-head');
  const outer = el('div', 'panel-body');
  header.append(el('h2', '', title), el('p', '', description));
  outer.append(body);
  team.append(header, outer);
  return team;
}

function branchesView(state: Status, details = false): HTMLElement {
  if (!state.branches.length) return el('p', 'empty', 'No branches have been registered.');
  const list = el('ol', 'branch-list');
  const byName = new Map(state.branches.map(branch => [branch.name, branch]));
  const byId = new Map(state.branches.map(branch => [branch.id, branch]));
  const grouped = new Map<string | null, Branch[]>();
  for (const b of state.branches) {
    const parent = b.parent === null ? undefined : byName.get(b.parent) ?? byId.get(b.parent);
    const key = parent?.id ?? null;
    if (!grouped.has(key)) grouped.set(key, []);
    grouped.get(key)!.push(b);
  }
  const rendered = new Set<string>();
  const limit = details ? 500 : 18;
  function branchRow(b: Branch, output: HTMLOListElement, depth: number) {
    if (rendered.has(b.id) || rendered.size >= limit) return;
    rendered.add(b.id);
    const li = el('li');
    const contents = el('div');
    const live = b.name === state.active || b.id === state.active;
    const row = el('div', 'branch-row' + (live ? ' current' : ''));
    const mark = el('span', 'tree-mark', '⑂');
    mark.setAttribute('aria-hidden', 'true');
    contents.append(mark, el('strong', '', b.name));
    const source = state.snapshots.find(s => s.id === b.source_snapshot)?.name ?? (b.source_snapshot === null ? null : short(b.source_snapshot));
    const ancestry = source ? 'From snapshot ' + source : b.parent ? 'Parent ' + b.parent : 'Root branch';
    contents.append(el('small', '', ancestry));
    if (details) {
      const generation = el('small', '', 'Generation: ' + b.generation);
      generation.title = 'Branch ID: ' + b.id;
      contents.append(generation);
    }
    row.append(contents);
    if (live) row.append(badge('ACTIVE', 'ok'));
    li.append(row);
    if (depth < 7) {
      const children = el('ol');
      for (const child of grouped.get(b.id) ?? []) branchRow(child, children, depth + 1);
      if (children.childElementCount) li.append(children);
    }
    output.append(li);
  }
  for (const b of grouped.get(null) ?? []) branchRow(b, list, 0);
  // Orphaned entries, cycles, and very deep trees cannot recurse indefinitely.
  for (const b of state.branches) branchRow(b, list, 0);
  if (rendered.size === state.branches.length) return list;
  const container = el('div');
  container.append(list, el('p','empty','Showing ' + rendered.size + ' of ' + state.branches.length + ' branches.'));
  return container;
}

function archivedBranchesView(state: Status): HTMLElement {
  const branches = state.archivedBranches;
  if (branches === null) return el('p','empty','This engine does not report archived branches.');
  if (branches.length === 0) return el('p','empty','No archived branches.');
  const names = new Map([...state.branches, ...branches].map(b => [b.id, b.name]));
  const snapshotNames = new Map(state.snapshots.map(s => [s.id, s.name]));
  const list = el('ul','archived-list timeline');
  const limit = 500;
  for (const branch of branches.slice(0, limit)) {
    const row = el('li', 'branch-row');
    const details = el('div');
    const name = el('strong','',branch.name);
    name.title = 'Branch ID: ' + branch.id;
    details.append(name);
    if (branch.parent !== null) details.append(el('small','','Parent: ' + (names.get(branch.parent) ?? branch.parent)));
    if (branch.source_snapshot !== null) {
      details.append(el('small','','From snapshot: ' + (snapshotNames.get(branch.source_snapshot) ?? short(branch.source_snapshot))));
    }
    details.append(el('small','','Retained generation: ' + branch.generation));
    row.append(details,badge('ARCHIVED'));
    list.append(row);
  }
  if (branches.length <= limit) return list;
  const container = el('div');
  container.append(list,el('p','empty','Showing ' + limit + ' of ' + branches.length + ' archived branches.'));
  return container;
}

function snapshotsView(state: Status, limit: number): HTMLElement {
  if (!state.snapshots.length) return el('p','empty','No snapshots yet. Create a checkpoint with the BranchState CLI.');
  const newest = [...state.snapshots].sort((a, b) => b.created - a.created).slice(0, limit);
  const list = el('ol', 'timeline');
  const branchNames = new Map([...state.branches, ...(state.archivedBranches ?? [])].map(b => [b.id, b.name]));
  for (const s of newest) {
    const row = el('li', 'time-row');
    const item = el('div');
    const name = el('strong', '', s.name || short(s.id));
    name.title = s.id;
    const branch = branchNames.get(s.branch) ?? s.branch;
    item.append(name, el('small', '', branch + ' · ' + pretty(s.consistency) + ' · ' + number.format(s.files) + (s.files === 1 ? ' file · ' : ' files · ') + bytes(s.bytes)));
    row.append(item, time(s.created));
    list.append(row);
  }
  if (newest.length === state.snapshots.length) return list;
  const container = el('div');
  container.append(list, el('p','empty','Showing the latest ' + newest.length + ' of ' + state.snapshots.length + ' snapshots.'));
  return container;
}

function stateBadge(status: string): HTMLElement {
  const s = status.toLowerCase();
  const cls = /failed|error|interrupted|abort/.test(s) ? 'error'
    : /complete|commit|recovered|success|verified|done/.test(s) ? 'ok'
    : /pending|start|run|prepar|in.progress/.test(s) ? 'pending' : '';
  return badge(pretty(status), cls);
}
function operationsView(state: Status, limit: number): HTMLElement {
  if (!state.operations.length) return el('p','empty','No operation records yet.');
  const outer = el('div', 'table-wrap');
  const table = el('table');
  const header = el('tr');
  for (const label of ['Operation', 'Target', 'Status', 'Started', 'ID']) {
    const th = el('th', '', label);
    th.scope = 'col';
    header.append(th);
  }
  const head = el('thead'), body = el('tbody');
  head.append(header);
  const ops = [...state.operations].sort((a,b) => b.started - a.started).slice(0, limit);
  for (const op of ops) {
    const row = el('tr');
    const status = el('td'), started = el('td'), id = el('td');
    const code = el('code', '', short(op.id));
    code.title = op.id;
    status.append(stateBadge(op.status));
    started.append(time(op.started));
    id.append(code);
    row.append(el('td','',pretty(op.kind)),el('td','',op.target || '—'),status,started,id);
    body.append(row);
  }
  table.append(head, body);
  outer.append(table);
  if (ops.length < state.operations.length) {
    outer.append(el('p','empty','Showing the latest ' + ops.length + ' of ' + state.operations.length + ' operations.'));
  }
  return outer;
}
function storageView(state: Status): HTMLElement {
  const list = el('ul', 'storage-list');
  for (const [label, description, value] of [
    ['Stored objects', 'Objects present in the local store.', number.format(state.storage.objects)],
    ['On-disk object size', 'Total size of stored objects reported by the engine.', bytes(state.storage.stored_bytes)],
  ]) {
    const row = el('li', 'storage-row');
    const details = el('div','',label);
    details.append(el('small','',description));
    row.append(details,el('strong','',value));
    list.append(row);
  }
  return list;
}
function stat(label: string,value: string, desc: string) {
  const slot = el('div','stat',label);
  slot.append(el('strong','',value),el('small','',desc));
  return slot;
}
function currentView(): View {
  const hash = location.hash.slice(1);
  return Object.hasOwn(headings, hash) ? hash as View : 'overview';
}

let previousRaw: string | null = null;
let currentState: Status | null = null;
let busy = false;
const notice = qs('#notice');
const section = qs('#section-content');
const refreshButton = qs<HTMLButtonElement>('#refresh');

function render() {
  const view = currentView();
  qs('#page-title').textContent = headings[view][0];
  qs('#subtitle').textContent = headings[view][1];
  for (const link of qs('#nav').querySelectorAll('a')) {
    if (link.hash === '#' + view) link.setAttribute('aria-current', 'page');
    else link.removeAttribute('aria-current');
  }
  if (!currentState) return;
  const s = currentState;
  qs('#crumb').textContent = s.project.name;
  qs('#active-name').textContent = s.branches.find(b=>b.id === s.active)?.name ?? (s.active || 'None');
  const projectId = qs('#project-id');
  projectId.textContent = short(s.project.id);
  projectId.title = s.project.id;
  qs('#active-summary').hidden = false;
  section.hidden = false;
  section.replaceChildren();
  if (view === 'overview') {
    const stats = el('div', 'stats');
    stats.append(
      stat('Branches', number.format(s.branches.length), 'Unarchived environments'),
      stat('Snapshots', number.format(s.snapshots.length), 'Recorded checkpoints'),
      stat('Objects', number.format(s.storage.objects), 'Local content store'),
      stat('Stored data', bytes(s.storage.stored_bytes), 'On-disk object size')
    );
    const grid = el('div','grid');
    grid.append(panel('Branch ancestry','Active branch and its related environments.',branchesView(s)),
      panel('Recent snapshots','Latest checkpoints first.',snapshotsView(s, 6)));
    section.append(stats,grid,panel('Recent operations','Latest recorded activity for this workspace.',operationsView(s, 6)));
  } else if (view === 'branches') {
    section.append(
      panel('Branch ancestry','Unarchived branches are grouped under their reported parent.',branchesView(s, true)),
      panel('Archived branches','Working state is retained. This dashboard is read only; use the CLI to unarchive a branch.',archivedBranchesView(s)),
    );
  } else if (view === 'snapshots') {
    section.append(panel('Recorded checkpoints','Files, logical bytes, and consistency as reported by the engine.',snapshotsView(s, 100)));
  } else if (view === 'operations') {
    section.append(panel('Recent operations','This dashboard only reads the engine journal. Use the CLI for recovery.',operationsView(s, 100)));
  } else {
    section.append(panel('Local storage metrics','Object data only; working generations and SQLite metadata are excluded.',storageView(s)));
  }
}

async function refresh() {
  if (busy) return;
  busy = true;
  refreshButton.disabled = true;
  try {
    const response = await fetch('/api/v1/status', {method:'GET', cache:'no-store', credentials:'same-origin', signal:AbortSignal.timeout(5000)});
    if (!response.ok) throw new Error('Status request failed');
    const raw = await response.text();
    if (previousRaw !== raw) {
      currentState = decode(raw);
      previousRaw = raw;
      render();
    }
    notice.hidden = true;
    qs('#connection').classList.remove('offline');
    qs('#connection-text').textContent = 'Connected';
    qs('#updated').textContent = 'Updated ' + timestamp.format(new Date());
  } catch {
    const message = currentState ? 'Connection lost. Showing the last loaded data.' : 'Cannot load data from the local BranchState engine. Check that the dashboard command is running, then refresh.';
    if (notice.textContent !== message) notice.textContent = message;
    notice.classList.add('error');
    notice.hidden = false;
    qs('#connection').classList.add('offline');
    qs('#connection-text').textContent = 'Disconnected';
  } finally {
    refreshButton.disabled = false;
    busy = false;
  }
}
refreshButton.addEventListener('click', () => { void refresh(); });
window.addEventListener('hashchange', render);
document.addEventListener('visibilitychange', () => { if (!document.hidden) void refresh(); });
window.setInterval(() => { if (!document.hidden) void refresh(); }, 15_000);
render();
void refresh();
