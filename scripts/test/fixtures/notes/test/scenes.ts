import { execError } from "../../../../../test/daemon.ts";
import type { Scene } from "../../../../../test/samples.ts";

const session = { cwd: "/w/app", github: { owner: "o", name: "app" }, gitBranch: "main", repos: [{ path: "lib", branch: "dev" }] };
const run: Scene["run"] = ({ command, args }) => {
  if (command === "git") return { stdout: args.includes("status") ? "On branch main\nnothing to commit\n" : "0123abc\n" };
  if (args[1] === "user") return JSON.stringify({ login: "ama", id: 1 });
  if (args[1] === "rate_limit") return "4999\n";
  if (args[0] === "issue") return "closed\n";
  return execError({ code: "ENOENT" });
};

export default [
  {
    name: "add-list-remove",
    about: "A note is added, listed with an old one, named in the list, and removed: each call finds what those before it left.",
    session,
    settings: { greeting: "やあ" },
    now: Date.UTC(2026, 11, 24),
    run,
    calls: [
      { method: "list" },
      { method: "add", params: { text: "牛乳" } },
      { method: "add", params: { text: "卵" }, now: Date.UTC(2026, 11, 25) },
      { method: "list", settings: {} },
      { method: "remove", params: (answers) => ({ id: (answers[1] as { id: string }).id }) },
      { method: "remove", params: (answers) => ({ id: (answers[2] as { id: string }).id }) },
    ],
  },
  {
    name: "failures",
    about: "What the person is told, and what only the log is: no text, no session, a file that is not JSON, gh that fails, a write in a method that reads.",
    session,
    files: { "notes.json": "{ broken" },
    run: (ran) => (ran.args[0] === "issue" ? execError({ stderr: "HTTP 404: Not Found\n" }) : run(ran)),
    calls: [
      { method: "add", params: { text: "" } },
      { method: "list", session: null },
      { method: "list" },
      { method: "close" },
      { method: "sneak" },
    ],
  },
  {
    name: "slow",
    about: "git takes too long, so that no time is left for the last command.",
    session,
    files: { "notes.json": { notes: [{ id: "n1", text: "前から", at: 1 }] } },
    run: (ran) => (ran.command === "git" ? { fails: execError({ killed: true, stdout: "0123" }), tookMs: 19_500 } : run(ran)),
    calls: [{ method: "list" }],
  },
  {
    name: "goes-on",
    about: "The commands run after the answer are the call's too.",
    run,
    calls: [{ start: true }, { method: "refresh" }],
  },
] satisfies Scene[];
