// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Chooses the repositories each working server's kanban shows (moved here from views/kanban.tsx of
// 4rtofl/Gasho.Legacy#8), and the board plugin that puts each one's cards in their columns. The daemon part of each
// working server offers the repositories in the folders Gasho can start sessions in, and keeps the choices in its own
// folder; the board plugins offered are the ones in its board plugins' folder. The left column finds and adds
// repositories, the right one holds those chosen with their board plugins.
import { Search, TriangleAlert, X } from "lucide-react";
import { Dialog } from "radix-ui";
import { useEffect, useState } from "react";
import { cn, useCall, useRequest, type MachineInfo } from "@gasho/plugin-sdk";
import type { PluginSet } from "../board-code.ts";
import { MAX_REPOS, type Board, type RepoOption } from "../types.ts";
import { Button, PortalScope, Select } from "./ui/parts";
import { DIALOG_OVERLAY, DIALOG_PANEL } from "./ui/styles";

/** What a working server watches: its repositories, and the board plugin of each that has one ({ path: name }). */
interface WatchChoice {
  paths: string[];
  plugins: Record<string, string>;
}

const samePlugins = (a: Record<string, string>, b: Record<string, string>): boolean =>
  JSON.stringify(Object.entries(a).sort()) === JSON.stringify(Object.entries(b).sort());

/** The one accent of the dialog, on what can be added and on saving. */
const ACCENT_TEXT = "text-emerald-600 dark:text-emerald-400";

/**
 * The repositories a working server offers. Both columns ask for them: the second ask finds the first still loading
 * and waits for it, so the list is read once each time the dialog opens (the daemon part keeps it for 30 seconds).
 */
const useOptions = (machine: string) => useRequest<RepoOption[]>({ machine, method: "options" }, { staleSeconds: 0 });

export function ReposDialog({
  open,
  onClose,
  machines,
  watched,
  pluginSet,
  reload,
}: {
  open: boolean;
  onClose: () => void;
  /** The working servers whose daemon part runs. */
  machines: MachineInfo[];
  /** What each one watches now; undefined until its board has been read. */
  watched: (machine: string) => WatchChoice | undefined;
  /** Each one's board plugins' folder, as last read. */
  pluginSet: (machine: string) => PluginSet | undefined;
  /** Reads a working server's board again. */
  reload: (machine: string) => void;
}) {
  const call = useCall();
  const [picked, setPicked] = useState<Record<string, WatchChoice>>({});
  const [query, setQuery] = useState("");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string>();
  const known = machines.flatMap((m) => (watched(m.id) ? [m.id] : [])).join("\n");
  useEffect(() => {
    if (!open) return;
    // Only when it opens: what is chosen stays while the machines change.
    setPicked(
      Object.fromEntries(
        machines.flatMap((m) => {
          const w = watched(m.id);
          return w ? [[m.id, w]] : [];
        }),
      ),
    );
    setQuery("");
    setError(undefined);
  }, [open]);
  useEffect(() => {
    if (!open) return;
    // A working server whose board arrives while this is open starts from what it watches, so saving does not empty it.
    setPicked((cur) => {
      const added = machines.flatMap((m) => {
        const w = m.id in cur ? undefined : watched(m.id);
        return w ? [[m.id, w] as const] : [];
      });
      return added.length === 0 ? cur : { ...cur, ...Object.fromEntries(added) };
    });
  }, [open, known]);

  const add = (machine: string, p: string) =>
    setPicked((cur) => {
      const c = cur[machine] ?? { paths: [], plugins: {} };
      if (c.paths.includes(p) || c.paths.length >= MAX_REPOS) return cur;
      return { ...cur, [machine]: { ...c, paths: [...c.paths, p] } };
    });
  const drop = (machine: string, p: string) =>
    setPicked((cur) => {
      const c = cur[machine];
      if (!c) return cur;
      const plugins = { ...c.plugins };
      delete plugins[p];
      return { ...cur, [machine]: { paths: c.paths.filter((x) => x !== p), plugins } };
    });
  const choosePlugin = (machine: string, p: string, name: string | undefined) =>
    setPicked((cur) => {
      const c = cur[machine];
      if (!c) return cur;
      const plugins = { ...c.plugins };
      if (name) plugins[p] = name;
      else delete plugins[p];
      return { ...cur, [machine]: { ...c, plugins } };
    });
  const save = async () => {
    const changed = machines.flatMap((m) => {
      const c = picked[m.id];
      const w = watched(m.id);
      if (!c) return [];
      const moved = JSON.stringify(c.paths) !== JSON.stringify(w?.paths);
      return moved || !samePlugins(c.plugins, w?.plugins ?? {}) ? [{ m, c, moved }] : [];
    });
    if (changed.length === 0) {
      onClose();
      return;
    }
    setSaving(true);
    setError(undefined);
    const results = await Promise.all(
      changed.map(({ m, c, moved }) =>
        call<Board>({
          machine: m.id,
          method: "watch",
          params: { paths: c.paths, plugins: c.plugins },
          summary: moved ? `表示するリポジトリを ${c.paths.length} 個にする` : "repo ごとのカンバン用のプラグインを変える",
        }),
      ),
    );
    for (const { m } of changed) reload(m.id);
    setSaving(false);
    const failed = results.flatMap((r, i) => (r.ok ? [] : [`${changed[i]?.m.name ?? ""}：${r.error}`]));
    if (failed.length > 0) setError(failed.join("\n"));
    else onClose();
  };
  const q = query.trim().toLowerCase();
  const chosen = Object.values(picked).reduce((n, c) => n + c.paths.length, 0);

  return (
    <Dialog.Root open={open} onOpenChange={(next) => !next && onClose()}>
      <Dialog.Portal>
        <PortalScope>
          <Dialog.Overlay className={DIALOG_OVERLAY} />
          <Dialog.Content aria-describedby={undefined} className={cn(DIALOG_PANEL, "flex w-[min(50rem,calc(100vw-2rem))] flex-col overflow-hidden p-0")}>
            <div className="flex h-10 shrink-0 items-center gap-2 border-b border-border pr-2.5 pl-4">
              <Dialog.Title className="flex-1 text-[13px] font-semibold">表示するリポジトリ</Dialog.Title>
              <Dialog.Close asChild>
                <button
                  type="button"
                  className="grid size-7 cursor-pointer place-items-center rounded-md text-muted-foreground transition-colors hover:bg-surface-hover hover:text-foreground"
                  aria-label="閉じる"
                >
                  <X className="size-3.5" />
                </button>
              </Dialog.Close>
            </div>

            {/* Side by side from the tablet width; one above the other on a phone, each scrolling on its own. */}
            <div className="grid h-[calc(100dvh-10rem)] max-h-[40rem] min-h-0 grid-cols-[minmax(0,1fr)] grid-rows-2 md:h-[min(26rem,calc(100dvh-10rem))] md:grid-cols-[21rem_minmax(0,1fr)] md:grid-rows-1">
              <div className="flex min-h-0 flex-col border-b border-border md:border-r md:border-b-0">
                <label className="flex h-12 shrink-0 items-center gap-2 border-b border-border px-3.5">
                  <Search className="size-4 shrink-0 text-muted-foreground" />
                  <input
                    value={query}
                    onChange={(e) => setQuery(e.target.value)}
                    placeholder="リポジトリを探す"
                    className="h-8 min-w-0 flex-1 bg-transparent font-mono text-[13px] outline-none placeholder:text-muted-foreground"
                    spellCheck={false}
                    autoComplete="off"
                  />
                </label>
                <div className="min-h-0 flex-1 overflow-y-auto p-1.5">
                  {machines.map((m) => (
                    <MachineOptions key={m.id} machine={m} choice={picked[m.id]} query={q} onAdd={(p) => add(m.id, p)} />
                  ))}
                </div>
              </div>

              <div className="flex min-h-0 flex-col">
                <p className="flex h-12 shrink-0 items-center border-b border-border px-4 text-xs text-neutral-600 tabular-nums dark:text-neutral-400">選択中 {chosen}</p>
                <div className="min-h-0 flex-1 overflow-y-auto px-2 py-1.5">
                  {machines.map((m) => (
                    <MachinePicked
                      key={m.id}
                      machine={m}
                      choice={picked[m.id]}
                      pluginSet={pluginSet(m.id)}
                      onDrop={(p) => drop(m.id, p)}
                      onPlugin={(p, name) => choosePlugin(m.id, p, name)}
                    />
                  ))}
                  {chosen === 0 && <p className="mx-6 my-12 text-center text-xs text-muted-foreground">リポジトリが選ばれていません</p>}
                </div>
              </div>
            </div>

            {error && <p className="shrink-0 border-t border-border px-4 py-2 text-xs whitespace-pre-line text-red-400">{error}</p>}
            <div className="flex h-13 shrink-0 items-center justify-end gap-2 border-t border-border pr-3 pl-4">
              <Dialog.Close asChild>
                <Button size="sm">キャンセル</Button>
              </Dialog.Close>
              <Button
                size="sm"
                variant="primary"
                className="bg-emerald-400 font-semibold text-emerald-950"
                isLoading={saving}
                loadingText="保存中…"
                onClick={() => void save()}
              >
                保存
              </Button>
            </div>
          </Dialog.Content>
        </PortalScope>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/** The left column's part for one working server: the repositories on GitHub it offers, each to be added. */
function MachineOptions({
  machine,
  choice,
  query,
  onAdd,
}: {
  machine: MachineInfo;
  /** What is chosen; undefined until the board has been read. */
  choice: WatchChoice | undefined;
  query: string;
  onAdd: (path: string) => void;
}) {
  const r = useOptions(machine.id);
  const options = r.data ?? [];
  const ticked = choice?.paths ?? [];
  const full = ticked.length >= MAX_REPOS;
  const onGitHub = options.filter((o) => o.github && (!query || `${o.github} ${o.path}`.toLowerCase().includes(query)));
  // Those chosen before show in the right column, as not on GitHub.
  const elsewhere = options.filter((o) => !o.github && !ticked.includes(o.path)).length;
  const waiting = !choice || (!r.data && r.loading);
  return (
    <section>
      <h3 className="mx-2.5 mt-2 mb-1 flex gap-1.5 text-[11px] font-normal text-muted-foreground">
        <span className="min-w-0 truncate">{machine.name}</span>
        <span className="ml-auto shrink-0 tabular-nums">
          {ticked.length} / {MAX_REPOS}
        </span>
      </h3>
      {!waiting &&
        onGitHub.map((o) => {
          const on = ticked.includes(o.path);
          const repo = o.github ?? o.path;
          const [owner, name] = repo.split("/");
          return (
            <button
              key={o.path}
              type="button"
              onClick={() => onAdd(o.path)}
              disabled={on || full}
              aria-label={on ? `${repo}（選択中）` : `${repo} を追加`}
              className={cn(
                "flex w-full items-center gap-2.5 rounded-[9px] px-2.5 py-[7px] text-left transition-colors",
                on || full ? "cursor-default" : "cursor-pointer hover:bg-surface-hover",
                on && "opacity-55",
                !on && full && "opacity-40",
              )}
            >
              <span className="min-w-0 flex-1">
                <span className="block truncate font-mono text-xs">
                  <span className="text-muted-foreground">{owner}/</span>
                  {name}
                </span>
                <span className="block truncate font-mono text-[10.5px] text-muted-foreground">{o.path}</span>
              </span>
              <span className={cn("shrink-0 text-[11px]", on || full ? "text-muted-foreground" : ACCENT_TEXT)}>{on ? "選択中" : "追加"}</span>
            </button>
          );
        })}
      {(waiting || onGitHub.length === 0) && (
        <p className="px-2.5 py-3 text-xs text-muted-foreground">
          {waiting ? "読み込み中…" : r.error ? r.error : query ? "一致するリポジトリがありません" : "選べるリポジトリがありません"}
        </p>
      )}
      {!waiting && !query && elsewhere > 0 && <p className="mx-2.5 mt-1 mb-2 text-[11px] text-muted-foreground">GitHub 以外のリポジトリ（{elsewhere}）は選べません</p>}
    </section>
  );
}

/**
 * The right column's part for one working server: the repositories chosen, each with its board plugin and a button
 * that takes it off. One chosen before that is no longer offered on GitHub says so, so that it can be taken off.
 */
function MachinePicked({
  machine,
  choice,
  pluginSet,
  onDrop,
  onPlugin,
}: {
  machine: MachineInfo;
  choice: WatchChoice | undefined;
  pluginSet: PluginSet | undefined;
  onDrop: (path: string) => void;
  onPlugin: (path: string, name: string | undefined) => void;
}) {
  const r = useOptions(machine.id);
  const paths = choice?.paths ?? [];
  if (paths.length === 0) return null;
  return (
    <section>
      <h3 className="mx-2 mt-2 mb-1 truncate text-[11px] font-normal text-muted-foreground">{machine.name}</h3>
      {!r.data && r.loading ? (
        <p className="px-2 py-3 text-xs text-muted-foreground">読み込み中…</p>
      ) : (
        paths.map((p) => {
          const option = r.data?.find((o) => o.path === p);
          const gone = r.data && !option?.github ? (option ? "GitHub にありません" : "見つかりません") : undefined;
          const repo = option?.github ?? p;
          const [owner, name] = option?.github ? option.github.split("/") : [];
          return (
            <div
              key={p}
              className="mb-1 flex items-center gap-2.5 rounded-[10px] border border-border bg-surface-raised py-2 pr-2 pl-3 motion-safe:animate-in motion-safe:fade-in-0 motion-safe:slide-in-from-bottom-1"
            >
              <span className="min-w-0 flex-1">
                {owner ? (
                  <span className="block truncate font-mono text-[13px]">
                    <span className="text-muted-foreground">{owner}/</span>
                    {name}
                  </span>
                ) : (
                  <span className="block truncate font-mono text-xs" title={p}>
                    {p}
                  </span>
                )}
                {gone && (
                  <span className="mt-0.5 flex items-center gap-1 text-[11px] text-muted-foreground">
                    <TriangleAlert className="size-3 shrink-0" />
                    {gone}
                  </span>
                )}
              </span>
              {!gone && <PluginSelect repo={repo} set={pluginSet} value={choice?.plugins[p]} onChange={(n) => onPlugin(p, n)} />}
              <button
                type="button"
                onClick={() => onDrop(p)}
                aria-label={`${repo} を外す`}
                className="grid size-7 shrink-0 cursor-pointer place-items-center rounded-[7px] text-muted-foreground transition-colors hover:bg-surface-hover hover:text-foreground"
              >
                <X className="size-3.5" />
              </button>
            </div>
          );
        })
      )}
    </section>
  );
}

/**
 * The board plugin of a chosen repository: none, or one in the working server's folder (those that cannot be used
 * too, so that one being written can be chosen), or the one chosen before, gone.
 */
function PluginSelect({ repo, set, value, onChange }: { repo: string; set: PluginSet | undefined; value: string | undefined; onChange: (name: string | undefined) => void }) {
  const names = set?.names ?? [];
  const broken = new Set(set?.problems.flatMap((p) => (p.plugin === undefined ? [] : [p.plugin])));
  return (
    <Select
      value={value ?? ""}
      onChange={(e) => onChange(e.target.value || undefined)}
      aria-label={`${repo} のカンバン用のプラグイン`}
      title="カードを置く列を決めるカンバン用のプラグイン"
      boxClassName="max-w-40 shrink-0"
      className={cn(
        "h-[30px] cursor-pointer rounded-lg border border-border bg-background font-mono text-xs outline-none focus-visible:ring-2 focus-visible:ring-ring/50",
        value ? "text-foreground" : "text-muted-foreground",
      )}
    >
      <option value="">プラグインなし</option>
      {names.map((n) => (
        <option key={n} value={n}>
          {broken.has(n) ? `${n}（読み込めません）` : n}
        </option>
      ))}
      {value && !names.includes(value) && <option value={value}>{set ? `${value}（ありません）` : value}</option>}
    </Select>
  );
}
