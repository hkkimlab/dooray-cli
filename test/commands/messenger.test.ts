import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { dispositionName } from "../../src/api/messenger.js";
import { fakeFetch, GOV_CONFIG, logsPage, msgs, ok, runCli, tempHome, type Route } from "../helpers.js";

const CH = "3000000000000001101";
const DM = "3000000000000001102";
const ME = "3000000000000001103";
const OTHER = "3000000000000001104";
const LOG = "3000000000000001105";
const M = "/messenger/v1/channels";

function home(): string {
  const h = tempHome();
  mkdirSync(join(h, ".config", "dooray"), { recursive: true });
  writeFileSync(join(h, ".config", "dooray", "config.yaml"), GOV_CONFIG);
  return h;
}

const channels: Route = {
  path: M,
  method: "GET",
  body: ok(
    [
      { id: CH, title: "개발방", type: "private", status: "normal", displayed: true, updatedAt: "2026-10-19T00:00:00+09:00" },
      { id: DM, title: null, type: "direct", status: "normal", displayed: true, updatedAt: "2026-10-18T00:00:00+09:00" },
      { id: "3000000000000001199", title: "보관방", type: "private", status: "archived", displayed: true, updatedAt: "2026-01-01T00:00:00+09:00" },
      { id: "3000000000000001198", title: "숨김", type: "direct", status: "normal", displayed: false, updatedAt: "2026-01-02T00:00:00+09:00" },
    ],
    4,
  ),
  repeat: true,
};

describe("messenger send", () => {
  it("--to by name sends a direct message", async () => {
    const f = fakeFetch([
      { path: "/common/v1/members", body: ok([{ id: OTHER, name: "홍길동" }], 1) },
      { method: "POST", path: `${M}/direct-send`, body: ok({ id: LOG }) },
    ]);
    const r = await runCli(["messenger", "send", "안녕하세요", "--to", "홍길동"], { home: home(), fetch: f });
    expect(r.code).toBe(0);
    expect(f.calls[1]!.body).toEqual({ text: "안녕하세요", organizationMemberId: OTHER });
  });

  it("--channel by title posts to logs; text from stdin", async () => {
    const f = fakeFetch([channels, { method: "POST", path: `${M}/${CH}/logs`, body: ok({ id: LOG, channelId: CH }) }]);
    const r = await runCli(["messenger", "send", "--channel", "개발", "--stdin"], { home: home(), fetch: f, stdin: "공지\n" });
    expect(r.code).toBe(0);
    expect(f.calls[1]!.body).toEqual({ text: "공지" });
  });

  it("--hook posts to the configured URL without the API token", async () => {
    const f = fakeFetch([{ method: "POST", path: "/services/1/2/abc", raw: "" }]);
    const r = await runCli(["messenger", "send", "배포 완료", "--hook", "alerts", "--bot-name", "CI"], { home: home(), fetch: f });
    expect(r.code).toBe(0);
    expect(f.calls[0]!.url.host).toBe("hook.dooray.com");
    expect(f.calls[0]!.body).toEqual({ botName: "CI", text: "배포 완료" });
    expect(f.calls[0]!.headers.get("authorization")).toBeNull();
  });

  it("unknown hook name, missing target and empty text are usage errors", async () => {
    expect((await runCli(["messenger", "send", "x", "--hook", "nope"], { home: home() })).code).toBe(2);
    expect((await runCli(["messenger", "send", "x"], { home: home() })).code).toBe(2);
    expect((await runCli(["messenger", "send", "--to", "me"], { home: home() })).code).toBe(2);
  });

  it("a failing hook is an API error", async () => {
    const f = fakeFetch([{ method: "POST", path: "/services/1/2/abc", status: 400, raw: "bad" }]);
    const r = await runCli(["messenger", "send", "x", "--hook", "alerts"], { home: home(), fetch: f });
    expect([r.code, r.err.trim()]).toEqual([5, "error: hook send failed 400"]);
  });
});

describe("messenger channels", () => {
  it("list hides archived/hidden unless --all; filters by type and search", async () => {
    const f = fakeFetch([channels]);
    const h = home();
    const r = await runCli(["messenger", "channel", "list"], { home: h, fetch: f });
    expect(r.out).toContain("개발방");
    expect(r.out).not.toContain("보관방");
    expect(r.out).not.toContain("숨김");
    const all = await runCli(["messenger", "channel", "list", "--all", "--type", "private"], { home: h, fetch: f });
    expect(all.out).toContain("보관방");
    expect(all.out).not.toContain(DM);
    const s = await runCli(["messenger", "channel", "list", "--search", "개발"], { home: h, fetch: f });
    expect(s.out).toMatch(new RegExp(`${CH}\\s+개발방\\s+private`));
  });

  it("create uses idType=member-id and member ids", async () => {
    const f = fakeFetch([
      { path: "/common/v1/members/me", body: ok({ id: ME }) },
      { method: "POST", path: M, body: ok({ id: CH }) },
    ]);
    await runCli(["messenger", "channel", "create", "--title", "새 방", "--member", "me", "--member", OTHER], { home: home(), fetch: f });
    expect(f.calls[1]!.url.searchParams.get("idType")).toBe("member-id");
    expect(f.calls[1]!.body).toEqual({ type: "private", title: "새 방", memberIds: [ME, OTHER], capacity: "100" });
  });

  it("join/leave use the documented members/join|leave with memberIds (default: me)", async () => {
    const f = fakeFetch([
      channels,
      { path: "/common/v1/members/me", body: ok({ id: ME }), repeat: true },
      { method: "POST", path: `${M}/${CH}/members/join`, body: ok(null) },
      { method: "POST", path: `${M}/${CH}/members/leave`, body: ok(null) },
    ]);
    const h = home();
    await runCli(["messenger", "channel", "join", CH], { home: h, fetch: f });
    expect(f.calls.find((c) => c.url.pathname.endsWith("/join"))!.body).toEqual({ memberIds: [ME] });
    expect((await runCli(["messenger", "channel", "leave", CH], { home: h })).code).toBe(2);
    await runCli(["messenger", "channel", "leave", CH, "--yes"], { home: h, fetch: f });
    expect(f.calls.find((c) => c.url.pathname.endsWith("/leave"))!.body).toEqual({ memberIds: [ME] });
  });
});

describe("messenger channel list participant names", () => {
  const PARK = "3000000000000001111";
  const KIM = "3000000000000001112";
  const GONE = "3000000000000001113";
  const GROUP = "3000000000000001121";
  const NAMED = "3000000000000001122";
  const people = (...ids: string[]) => ({ participants: ids.map((id) => ({ type: "member", member: { organizationMemberId: id } })) });
  const meOf = { member: { organizationMemberId: ME }, role: "member" };
  const list: Route = {
    path: M,
    method: "GET",
    body: ok(
      [
        { id: DM, title: null, type: "direct", status: "normal", updatedAt: "2026-10-20T00:00:00+09:00", users: people(ME, PARK), me: meOf },
        { id: GROUP, title: "", type: "private", status: "normal", updatedAt: "2026-10-19T00:00:00+09:00", users: people(PARK, ME, KIM, GONE), me: meOf },
        { id: NAMED, title: "개발방", type: "private", status: "normal", updatedAt: "2026-10-18T00:00:00+09:00", users: people(ME, KIM), me: meOf },
      ],
      3,
    ),
    repeat: true,
  };
  const member = (id: string, name: string): Route => ({ path: `/common/v1/members/${id}`, body: ok({ id, name }) });
  const gone: Route = { path: `/common/v1/members/${GONE}`, status: 404, body: { header: { resultCode: -1, resultMessage: "no", isSuccessful: false } }, repeat: true };
  const named = () => [list, member(ME, "나사용"), member(PARK, "박진숙"), member(KIM, "김낙균"), gone];

  it("json adds participants (me included, API order) and meId; untitled names fall back to empty, never the id", async () => {
    const r = await runCli(["messenger", "channel", "list", "-o", "json"], { home: home(), fetch: fakeFetch(named()) });
    const data = JSON.parse(r.out);
    expect(data[0]).toMatchObject({ id: DM, title: null, meId: ME, users: people(ME, PARK), participants: [{ organizationMemberId: ME, name: "나사용" }, { organizationMemberId: PARK, name: "박진숙" }] });
    expect(data[1].participants).toEqual([
      { organizationMemberId: PARK, name: "박진숙" },
      { organizationMemberId: ME, name: "나사용" },
      { organizationMemberId: KIM, name: "김낙균" },
      { organizationMemberId: GONE, name: "" },
    ]);
    // titled channels get names too (after the untitled ones)
    expect(data[2]).toMatchObject({ title: "개발방", participants: [{ organizationMemberId: ME, name: "나사용" }, { organizationMemberId: KIM, name: "김낙균" }] });
  });

  describe("name budget", () => {
    const T = Array.from({ length: 9 }, (_, i) => String(3000000000000001130n + BigInt(i)));
    // the titled room is newest, so it comes first in the list; the untitled one is still named first
    const rooms: Route = {
      path: M,
      method: "GET",
      body: ok(
        [
          { id: NAMED, title: "전체방", type: "private", status: "normal", updatedAt: "2026-10-20T00:00:00+09:00", users: people(ME, ...T), me: meOf },
          { id: GROUP, title: null, type: "private", status: "normal", updatedAt: "2026-10-19T00:00:00+09:00", users: people(ME, PARK, KIM), me: meOf },
        ],
        2,
      ),
      repeat: true,
    };
    const everyone = () => [rooms, member(ME, "나사용"), member(PARK, "박진숙"), member(KIM, "김낙균"), ...T.map((id, i) => member(id, `사람${i}`))];
    /** each member lookup moves the clock 2 seconds */
    const ticking = (routes: Route[]) => {
      const clock = { t: 0 };
      const f = fakeFetch(routes);
      const fn = Object.assign(
        async (input: string | URL | Request, init?: RequestInit) => {
          if (String(input).includes("/common/")) clock.t += 2000;
          return f(input, init);
        },
        { calls: f.calls },
      );
      return { fetch: fn as typeof fetch, calls: f.calls, now: () => clock.t };
    };
    const asked = (calls: { url: URL }[]) => calls.map((c) => c.url.pathname).filter((p) => p.startsWith("/common/"));

    it("stops asking when the budget runs out: untitled rooms first, the rest stay nameless", async () => {
      const t = ticking(everyone());
      const r = await runCli(["messenger", "channel", "list", "-o", "json", "--name-budget", "1"], { home: home(), fetch: t.fetch, now: t.now });
      expect(r.code).toBe(0);
      const data = JSON.parse(r.out);
      // the 8 lookups that start together: me, the two untitled people, then the first 5 of the titled room
      expect(asked(t.calls).sort()).toEqual([ME, PARK, KIM, ...T.slice(0, 5)].map((id) => `/common/v1/members/${id}`).sort());
      expect(data[1].participants.map((p: { name: string }) => p.name)).toEqual(["나사용", "박진숙", "김낙균"]);
      expect(data[0].participants.map((p: { name: string }) => p.name)).toEqual(["나사용", "사람0", "사람1", "사람2", "사람3", "사람4", "", "", "", ""]);
      expect(r.err).toContain("names: 4 members have no name");
    });

    it("cached names always come back, and --name-budget 0 asks nothing new", async () => {
      const h = home();
      await runCli(["messenger", "channel", "list", "--name-budget", "1"], { ...(() => { const t = ticking(everyone()); return { fetch: t.fetch, now: t.now }; })(), home: h });
      const f = fakeFetch([rooms]);
      const r = await runCli(["messenger", "channel", "list", "-o", "json", "--name-budget", "0"], { home: h, fetch: f });
      expect(r.code).toBe(0);
      expect(asked(f.calls)).toEqual([]);
      const data = JSON.parse(r.out);
      expect(data[1].participants.map((p: { name: string }) => p.name)).toEqual(["나사용", "박진숙", "김낙균"]);
      // what the last run found within its budget is here; the rest is still empty
      expect(data[0].participants.map((p: { name: string }) => p.name)).toEqual(["나사용", "사람0", "사람1", "사람2", "사람3", "사람4", "", "", "", ""]);
    });

    it("--name-budget 0 without a cache leaves every name empty", async () => {
      const f = fakeFetch([rooms]);
      const r = await runCli(["messenger", "channel", "list", "-o", "json", "--name-budget", "0"], { home: home(), fetch: f });
      expect(asked(f.calls)).toEqual([]);
      expect(JSON.parse(r.out)[1].participants.every((p: { name: string }) => p.name === "")).toBe(true);
    });

    it("--name-budget must be a whole number of seconds, 0 or more", async () => {
      for (const bad of ["-1", "1.5", "x"]) {
        const r = await runCli(["messenger", "channel", "list", "--name-budget", bad], { home: home(), fetch: fakeFetch([rooms]) });
        expect(r.code).not.toBe(0);
        expect(r.err).toMatch(/--name-budget/);
      }
    });
  });

  it("a blank title counts as no title; without meId every participant is shown", async () => {
    const odd: Route = {
      path: M,
      method: "GET",
      body: ok(
        [
          { id: DM, title: "  ", type: "direct", status: "normal", updatedAt: "2026-10-20T00:00:00+09:00", users: people(ME, PARK), me: meOf },
          { id: GROUP, title: null, type: "private", status: "normal", updatedAt: "2026-10-19T00:00:00+09:00", users: people(ME, PARK, KIM) },
        ],
        2,
      ),
      repeat: true,
    };
    const r = await runCli(["messenger", "channel", "list"], { home: home(), fetch: fakeFetch([odd, member(ME, "나사용"), member(PARK, "박진숙"), member(KIM, "김낙균")]) });
    expect(r.out).toMatch(new RegExp(`${DM}\\s+박진숙\\s+direct`));
    expect(r.out).toMatch(new RegExp(`${GROUP}\\s+나사용, 박진숙, 김낙균\\s+private`));
  });

  it("the table shows the other participants' names when a channel has no title", async () => {
    const r = await runCli(["messenger", "channel", "list"], { home: home(), fetch: fakeFetch(named()) });
    expect(r.out).toMatch(new RegExp(`${DM}\\s+박진숙\\s+direct`));
    expect(r.out).toMatch(new RegExp(`${GROUP}\\s+박진숙, 김낙균\\s+private`));
    expect(r.out).toMatch(new RegExp(`${NAMED}\\s+개발방\\s+private`));
    expect(r.out).not.toContain("나사용");
    expect(r.out).not.toContain(GONE + ",");
  });

  it("names come from the cache on the next run", async () => {
    const h = home();
    await runCli(["messenger", "channel", "list"], { home: h, fetch: fakeFetch(named()) });
    const f = fakeFetch([list, gone]);
    const r = await runCli(["messenger", "channel", "list"], { home: h, fetch: f });
    expect(r.code).toBe(0);
    expect(r.out).toContain("박진숙, 김낙균");
    expect(f.calls.map((c) => c.url.pathname).filter((p) => p.startsWith("/common/"))).toEqual([`/common/v1/members/${GONE}`]);
  });
});

describe("messenger logs/thread/reply/edit/delete", () => {
  it("logs prints oldest-first with sender names", async () => {
    const f = fakeFetch([
      channels,
      {
        path: `${M}/${CH}/logs`,
        body: ok([
          { id: "2", type: "NORMAL", sentAt: "2026-10-19T11:00:00+09:00", sender: { member: { organizationMemberId: OTHER } }, text: "두번째" },
          { id: "1", type: "NORMAL", sentAt: "2026-10-19T10:00:00+09:00", sender: { member: { organizationMemberId: ME } }, text: "첫번째" },
        ]),
      },
      { path: `/common/v1/members/${OTHER}`, body: ok({ id: OTHER, name: "홍길동" }) },
      { path: `/common/v1/members/${ME}`, body: ok({ id: ME, name: "나사용" }) },
    ]);
    const r = await runCli(["messenger", "logs", "개발방", "-n", "2"], { home: home(), fetch: f });
    expect(f.calls[1]!.url.searchParams.get("size")).toBe("2");
    expect(r.out).toMatch(/1\s+2026-10-19T10:00:00\+09:00\s+나사용\s+첫번째[\s\S]*2\s+2026-10-19T11:00:00\+09:00\s+홍길동\s+두번째/);
  });


  it("logs keep names the API sent, fill missing ones, and leave unknown senders nameless", async () => {
    const GONE = "3000000000000001113";
    const f = fakeFetch([
      {
        path: `${M}/${CH}/logs`,
        body: logsPage(
          [
            { id: "3", type: "NORMAL", sentAt: "2026-10-19T12:00:00+09:00", sender: { member: { organizationMemberId: GONE } }, text: "c" },
            { id: "2", type: "NORMAL", sentAt: "2026-10-19T11:00:00+09:00", sender: { member: { organizationMemberId: OTHER } }, text: "b" },
            { id: "1", type: "NORMAL", sentAt: "2026-10-19T10:00:00+09:00", sender: { member: { organizationMemberId: ME, name: "보낸이름" } }, text: "a" },
          ],
          false,
        ),
      },
      { path: `/common/v1/members/${OTHER}`, body: ok({ id: OTHER, name: "홍길동" }) },
      { path: `/common/v1/members/${GONE}`, status: 404, body: { header: { resultCode: -1, resultMessage: "no", isSuccessful: false } } },
    ]);
    const r = await runCli(["messenger", "logs", CH, "-o", "json"], { home: home(), fetch: f });
    expect(JSON.parse(r.out).map((l: { sender: { member: { name: string } } }) => l.sender.member.name)).toEqual(["보낸이름", "홍길동", ""]);
    expect(f.calls.some((c) => c.url.pathname === `/common/v1/members/${ME}`)).toBe(false);
  });

  it("thread on a new message, and on an existing message (--log)", async () => {
    const f = fakeFetch([
      { method: "POST", path: `${M}/${CH}/threads/create-and-send`, body: ok({ id: "t1", channelId: "3000000000000001150" }) },
      { method: "POST", path: `${M}/${CH}/logs/${LOG}/threads/create-and-send`, body: ok({ id: "t2", channelId: "3000000000000001151" }) },
    ]);
    const h = home();
    const a = await runCli(["messenger", "thread", CH, "본문", "--thread-text", "글타래"], { home: h, fetch: f });
    expect(f.calls[0]!.body).toEqual({ text: "본문", threadText: "글타래" });
    expect(a.out).toContain("3000000000000001150");
    await runCli(["messenger", "thread", CH, "답", "--log", LOG], { home: h, fetch: f });
    expect(f.calls[1]!.body).toEqual({ text: "답" });
  });

  it("reply, edit and delete a message", async () => {
    const f = fakeFetch([
      { method: "POST", path: `${M}/${CH}/logs/${LOG}/reply`, body: ok({ id: "r1", channelId: CH }) },
      { method: "PUT", path: `${M}/${CH}/logs/${LOG}`, body: ok(null) },
      { method: "DELETE", path: `${M}/${CH}/logs/${LOG}`, body: ok(null) },
    ]);
    const h = home();
    await runCli(["messenger", "reply", CH, LOG, "답장"], { home: h, fetch: f });
    expect(f.calls[0]!.body).toEqual({ text: "답장" });
    await runCli(["messenger", "edit", CH, LOG, "수정"], { home: h, fetch: f });
    expect(f.calls[1]!.body).toEqual({ text: "수정" });
    expect((await runCli(["messenger", "delete", CH, LOG], { home: h })).code).toBe(2);
    expect((await runCli(["messenger", "delete", CH, LOG, "--yes"], { home: h, fetch: f })).code).toBe(0);
  });
});

describe("messenger logs paging, range and --count-only", () => {
  const LOGS = `${M}/${CH}/logs`;
  const json = async (args: string[], routes: Route[]) => {
    const f = fakeFetch(routes);
    const r = await runCli(["messenger", "logs", CH, "-o", "json", ...args], { home: home(), fetch: f });
    return { r, f, data: r.code === 0 ? JSON.parse(r.out) : undefined };
  };
  const seqOf = (ls: { seq: number }[]) => ls.map((l) => l.seq);
  const sizes = (f: ReturnType<typeof fakeFetch>) => f.calls.map((c) => [c.url.searchParams.get("size"), c.url.searchParams.get("logId")]);

  it("-n 20 (default) is still one request of size 20, oldest first", async () => {
    const { f, data } = await json([], [{ path: LOGS, body: logsPage(msgs(100, 81), true) }]);
    expect(sizes(f)).toEqual([["20", null]]);
    expect(seqOf(data)).toEqual(seqOf(msgs(100, 81)).reverse());
  });

  it("-n 1500 pages with logId; progress goes to stderr (hidden by --quiet), stdout stays clean", async () => {
    const routes = (): Route[] => [
      { path: LOGS, body: logsPage(msgs(2000, 1001), true) },
      { path: LOGS, body: logsPage(msgs(1000, 501), true) },
    ];
    const { r, f, data } = await json(["-n", "1500"], routes());
    expect(sizes(f)).toEqual([["1000", null], ["500", "L1001"]]);
    expect([data.length, data[0].seq, data.at(-1).seq]).toEqual([1500, 501, 2000]);
    expect(r.err).toMatch(/1500 messages, oldest 2026-09-30T23:21:00/);
    expect((await json(["-n", "1500", "--quiet"], routes())).r.err).toBe("");
  });

  it("--all walks back to the first message", async () => {
    const { f, data } = await json(["--all"], [
      { path: LOGS, body: logsPage(msgs(1030, 31), true) },
      { path: LOGS, body: logsPage(msgs(30, 1), false) },
    ]);
    expect(sizes(f)).toEqual([["1000", null], ["1000", "L31"]]);
    expect(data).toHaveLength(1030);
  });

  it("usage errors: -n with --all, bad -n, since after until, bad dates, -n with --count-only", async () => {
    const code = async (...a: string[]) => (await runCli(["messenger", "logs", CH, ...a], { home: home() })).code;
    expect(await code("-n", "5", "--all")).toBe(2);
    expect(await code("-n", "0")).toBe(2);
    expect(await code("-n", "1.5")).toBe(2);
    expect(await code("--since", "2026-10-02", "--until", "2026-10-01")).toBe(2);
    expect(await code("--since", "yesterday")).toBe(2);
    expect(await code("--count-only", "-n", "5")).toBe(2);
  });

  it("--since/--until include both ends; a date-only --until includes the whole day", async () => {
    // seq 1439 = 2026-10-01 23:59 KST, seq 1440 = 2026-10-02 00:00 KST
    const { f, data } = await json(["--since", "2026-10-01 23:58", "--until", "2026-10-01"], [
      { path: LOGS, body: logsPage(msgs(1445, 1430), true) },
    ]);
    expect(seqOf(data)).toEqual([1438, 1439]);
    expect(sizes(f)).toEqual([["1000", null]]);
  });

  it("--until alone drops newer messages and reads to the start; -n keeps the newest n in range", async () => {
    const until = ["--until", "2026-10-01T00:07:00+09:00"];
    expect(seqOf((await json(until, [{ path: LOGS, body: logsPage(msgs(10, 1), false) }])).data)).toEqual([1, 2, 3, 4, 5, 6, 7]);
    expect(seqOf((await json([...until, "-n", "2"], [{ path: LOGS, body: logsPage(msgs(10, 1), false) }])).data)).toEqual([6, 7]);
  });

  it("--count-only alone: one size=1 request, the latest seq as an upper bound", async () => {
    const { f, data } = await json(["--count-only"], [{ path: LOGS, body: logsPage(msgs(2054, 2054), true) }]);
    expect(sizes(f)).toEqual([["1", null]]);
    expect(data).toEqual({ channelId: CH, latestSeq: 2054, approximate: true });
    const t = await runCli(["messenger", "logs", CH, "--count-only"], { home: home(), fetch: fakeFetch([{ path: LOGS, body: logsPage(msgs(2054, 2054), true) }]) });
    expect(t.out).toMatch(/CHANNEL_ID\s+LATEST_SEQ\s+COUNT\n3000000000000001101\s+2054\s+<= 2054/);
  });

  it("--count-only --all fetches everything and counts by type", async () => {
    const { data } = await json(["--count-only", "--all"], [
      { path: LOGS, body: logsPage([...msgs(5, 4, "FILE"), ...msgs(3, 2)], true) },
      { path: LOGS, body: logsPage(msgs(1, 1, "SYSTEM"), false) },
    ]);
    expect(data).toEqual({
      channelId: CH,
      latestSeq: 5,
      count: 5,
      byType: { FILE: 2, NORMAL: 2, SYSTEM: 1 },
      oldest: msgs(1, 1)[0]!.sentAt,
      newest: msgs(5, 5)[0]!.sentAt,
    });
  });

  it("--count-only with a range counts only the range; csv has the same columns", async () => {
    const f = fakeFetch([{ path: LOGS, body: logsPage(msgs(10, 1), false) }]);
    const r = await runCli(["messenger", "logs", CH, "--count-only", "--until", "2026-10-01T00:07:00+09:00", "-o", "csv"], { home: home(), fetch: f });
    expect(r.out.split("\n")[0]).toBe("CHANNEL_ID,LATEST_SEQ,COUNT,OLDEST,NEWEST,BY_TYPE");
    expect(r.out.split("\n")[1]).toMatch(/^3000000000000001101,10,7,.*,NORMAL=7$/);
  });

  it("table and csv output carry a SEQ column", async () => {
    const f = fakeFetch([{ path: LOGS, body: logsPage(msgs(2, 1), false) }]);
    const r = await runCli(["messenger", "logs", CH, "-n", "2", "-o", "csv"], { home: home(), fetch: f });
    expect(r.out.split("\n").slice(0, 2)).toEqual(["ID,SEQ,SENT,SENDER,TEXT,FILE", `L1,1,${msgs(1, 1)[0]!.sentAt},NORMAL,,`]);
  });
});

describe("messenger files", () => {
  const FILE_ID = "3000000000000001106";
  const FILES = `${M}/${CH}/files`;

  it("logs show the file id of a file message", async () => {
    const log = { ...msgs(1, 1, "FILE")[0]!, text: "a.pdf", file: { id: FILE_ID, fileName: "a.pdf" } };
    const f = fakeFetch([{ path: `${M}/${CH}/logs`, body: logsPage([log], false) }]);
    const r = await runCli(["messenger", "logs", CH, "-o", "csv"], { home: home(), fetch: f });
    expect(r.out.split("\n")[1]).toMatch(new RegExp(`,a\\.pdf,${FILE_ID}$`));
  });

  it("upload posts the file as the `attach` part and follows the 307", async () => {
    const src = join(tempHome(), "보고서.txt");
    writeFileSync(src, "U");
    const f = fakeFetch([
      { method: "POST", path: FILES, status: 307, raw: "", headers: { location: `https://file-api.gov-dooray.com/uploads${FILES}` } },
      { method: "POST", path: `/uploads${FILES}`, body: ok({ id: FILE_ID, log: { id: LOG } }) },
    ]);
    const r = await runCli(["messenger", "upload", CH, src, "-o", "json"], { home: home(), fetch: f });
    expect(JSON.parse(r.out)).toEqual({ fileId: FILE_ID, logId: LOG });
    const part = (f.calls[1]!.body as FormData).get("attach") as File;
    expect(part.name).toBe("보고서.txt");
    expect(await part.text()).toBe("U");
  });

  it("dispositionName re-decodes UTF-8 names that fetch exposes as latin1", () => {
    const res = (v: string) => new Response("", { headers: { "content-disposition": v } });
    expect(dispositionName(res(`attachment;fileName="${Buffer.from("한글 (1).txt").toString("latin1")}";`))).toBe("한글 (1).txt");
    expect(dispositionName(res('attachment;fileName="a.txt";'))).toBe("a.txt");
    expect(dispositionName(new Response(""))).toBeUndefined();
  });

  it("download names the file from Content-Disposition; -O overrides; unsafe names are refused", async () => {
    const dl = (name: string): Route => ({ path: FILES + "/" + FILE_ID, raw: "D", headers: { "content-disposition": `attachment;fileName="${name}";` } });
    const h = home();
    const out = join(h, "out.bin");
    const f = fakeFetch([dl("a.txt"), dl("../bad")]);
    expect((await runCli(["messenger", "download", CH, FILE_ID, "-O", out], { home: h, fetch: f })).code).toBe(0);
    expect(readFileSync(out, "utf8")).toBe("D");
    expect(f.calls[0]!.url.searchParams.get("media")).toBe("raw");
    expect((await runCli(["messenger", "download", CH, FILE_ID], { home: h, fetch: f })).err).toContain("unsafe file name");
  });
});
