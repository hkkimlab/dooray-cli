import { DAY, HOUR, type Cache } from "./cache.js";
import type { Client } from "./client.js";
import { notFound, usageError } from "./errors.js";

/** Dooray ids are 15+ digit numbers; anything shorter is a name, code or post number. */
export const isId = (s: string): boolean => /^\d{15,}$/.test(s);

export interface MatchOpts<T> {
  kind: string;
  name: (t: T) => string;
  id: (t: T) => string;
}

const MAX_SAMPLES = 5;

/**
 * Exact name first, then a unique case-insensitive partial match.
 * Several matches stop with the candidate list (usage error); none is not-found.
 */
export function matchByName<T>(items: readonly T[], query: string, o: MatchOpts<T>): T {
  const exact = items.filter((t) => o.name(t) === query);
  if (exact.length === 1) return exact[0]!;
  const q = query.toLowerCase();
  const pool = exact.length > 1 ? exact : items.filter((t) => o.name(t).toLowerCase().includes(q));
  if (pool.length === 1) return pool[0]!;
  const list = (ts: readonly T[]) => ts.map((t) => `  - ${o.name(t)} (${o.id(t)})`).join("\n");
  if (pool.length > 1) {
    throw usageError(`${pool.length} ${o.kind}s match '${query}'; use the id or a more specific name:\n${list(pool)}`);
  }
  const samples = items.length ? `\ncandidates:\n${list(items.slice(0, MAX_SAMPLES))}` : "";
  throw notFound(`no ${o.kind} matches '${query}'${samples}`);
}

export type DoorayUrl =
  | { kind: "post"; postId: string; projectId?: string }
  | { kind: "wiki"; wikiId: string; pageId: string }
  | { kind: "mail"; mailbox: string | null; mailId: string };

const DOORAY_HOST = /^([\w-]+\.)*(gov-)?dooray\.(com|co\.kr)$/;

/** Parses task/wiki/mail URLs from commercial and gov Dooray hosts. */
export function parseDoorayUrl(input: string): DoorayUrl | null {
  if (!URL.canParse(input)) return null;
  const u = new URL(input);
  if (!/^https?:$/.test(u.protocol) || !DOORAY_HOST.test(u.hostname)) return null;
  const p = u.pathname.split("/").filter(Boolean);
  const id = (s: string | undefined) => (s && /^\d+$/.test(s) ? s : undefined);
  const [a, b, c, d] = p;
  if (a === "task" && b === "to" && id(c)) return { kind: "post", postId: c! };
  if (a === "task" && id(b) && id(c)) return { kind: "post", projectId: b!, postId: c! };
  if (a === "project" && b === "tasks" && id(c)) return { kind: "post", postId: c! };
  if (a === "project" && b && isId(b) && c && isId(c) && !d) return { kind: "post", projectId: b, postId: c };
  if (a === "wiki" && id(b) && id(c)) return { kind: "wiki", wikiId: b!, pageId: c! };
  if (a === "mail") {
    const last = p.at(-1);
    if (!last || !/^\d{15,}$/.test(last)) return null;
    return { kind: "mail", mailbox: b === "systems" && p.length === 4 ? c! : null, mailId: last };
  }
  return null;
}

export interface ProjectRef {
  id: string;
  code: string;
  wikiId?: string;
  driveId?: string;
}

interface ApiProject {
  id: string;
  code: string;
  wiki?: { id?: string };
  drive?: { id?: string };
}

const toRef = (p: ApiProject): ProjectRef => ({ id: p.id, code: p.code, wikiId: p.wiki?.id, driveId: p.drive?.id });

/** Project id/code → ref. My projects first, then the private list (private projects only appear there). */
export async function resolveProject(client: Client, cache: Cache, input: string): Promise<ProjectRef> {
  if (isId(input)) return { id: input, code: input };
  const opts = { kind: "project", name: (p: ProjectRef) => p.code, id: (p: ProjectRef) => p.id };
  const mine = await cache.get("projects", HOUR, async () =>
    (await client.list<ApiProject>("/project/v1/projects", { member: "me" })).map(toRef),
  );
  if (mine.some((p) => p.code.toLowerCase().includes(input.toLowerCase()))) return matchByName(mine, input, opts);
  const priv = await cache.get("projects-private", HOUR, async () =>
    (await client.list<ApiProject>("/project/v1/projects", { member: "me", type: "private" })).map(toRef),
  );
  return matchByName([...mine, ...priv], input, opts);
}

interface ApiMember {
  id: string;
  name: string;
  userCode?: string;
  externalEmailAddress?: string;
}

/** Member lookups in flight at once: keeps hundreds of ids from flooding the API. */
const NAME_LOOKUPS_AT_ONCE = 8;

/** fn over items with at most `limit` running at a time; results keep input order. */
async function mapLimit<T, R>(items: readonly T[], limit: number, fn: (t: T) => Promise<R>): Promise<R[]> {
  const out: R[] = new Array(items.length);
  let next = 0;
  const worker = async () => {
    while (next < items.length) {
      const i = next++;
      out[i] = await fn(items[i]!);
    }
  };
  await Promise.all(Array.from({ length: Math.min(limit, items.length) }, worker));
  return out;
}

const fetchName = async (client: Client, id: string, signal?: AbortSignal): Promise<string> => {
  const m = await client.call<ApiMember>("GET", `/common/v1/members/${id}`, { signal });
  if (!m?.name) throw new Error("member has no name");
  return m.name;
};

/**
 * Stop asking for new names once `now()` reaches `deadline` (ms), and give up lookups still running
 * (and their retry waits) when that much real time has passed; cached names still come back.
 */
export interface NameBudget {
  deadline: number;
  now: () => number;
}

const nameKey = (id: string) => `member-names/${id}`;
/** setTimeout fires at once above this; a longer budget simply never stops running lookups. */
const MAX_TIMER_MS = 2 ** 31 - 1;
const cacheable = (id: string) => /^\d+$/.test(id);

/**
 * id → name for each distinct id, undefined when the lookup fails or was not made (never the id itself).
 * Ids are asked in the given order. With a cache, found names are kept for a day per id (written as
 * each one is found) and failures are not cached. With a budget, cached names always come back, no
 * new lookup starts after the deadline and ones still running are given up; those ids stay undefined.
 */
export async function lookupMemberNames(
  client: Client,
  ids: Iterable<string>,
  cache?: Cache,
  budget?: NameBudget,
): Promise<Map<string, string | undefined>> {
  const unique = [...new Set(ids)];
  const cached = cache ? await Promise.all(unique.map((id) => (cacheable(id) ? cache.peek<string>(nameKey(id), DAY) : undefined))) : [];
  const stop = new AbortController();
  const left = budget ? budget.deadline - budget.now() : Infinity;
  const timer = left > 0 && left <= MAX_TIMER_MS ? setTimeout(() => stop.abort(new Error("name budget ran out")), left) : undefined;
  const signal = budget ? stop.signal : undefined;
  const timeLeft = () => !stop.signal.aborted && (!budget || budget.now() < budget.deadline);
  const lookup = async (id: string, i: number): Promise<string | undefined> => {
    if (cached[i] !== undefined) return cached[i];
    if (!timeLeft()) return undefined;
    const ask = () => fetchName(client, id, signal);
    return (cache && cacheable(id) ? cache.get(nameKey(id), DAY, ask) : ask()).catch(() => undefined);
  };
  try {
    const names = await mapLimit(unique.map((id, i) => [id, i] as const), NAME_LOOKUPS_AT_ONCE, ([id, i]) => lookup(id, i));
    return new Map(unique.map((id, i) => [id, names[i]]));
  } finally {
    clearTimeout(timer);
  }
}

/** id → name for each distinct id; failures fall back to the id. */
export async function memberNames(client: Client, ids: Iterable<string>): Promise<Map<string, string>> {
  const found = await lookupMemberNames(client, ids);
  return new Map([...found].map(([id, name]) => [id, name ?? id]));
}

/** me | id | email | name → organization member id (common member id == organizationMemberId). */
export async function resolveMember(client: Client, input: string): Promise<string> {
  if (isId(input)) return input;
  if (input.toLowerCase() === "me") return (await client.call<ApiMember>("GET", "/common/v1/members/me")).id;
  const query = input.includes("@") ? { externalEmailAddresses: input } : { name: input };
  const found = await client.list<ApiMember>("/common/v1/members", query);
  return matchByName(found, input, {
    kind: "member",
    name: (m) => (input.includes("@") ? (m.externalEmailAddress ?? "") : m.name),
    id: (m) => `${m.id}${m.userCode ? ", " + m.userCode : ""}`,
  }).id;
}
