// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The tab of one issue or pull request of a worktree: its title and state, the parts of sections/ (the buttons that
// change the state at the end of its line, the rows of assignees, labels and a pull request's branches, and blocks such
// as the merge), and the tabs of tabs/ (the conversation, and for a pull request its commits, checks and files). After
// a change, gasho-daemon drops what it kept of the repository, so reading again shows GitHub as it is now. A screen wide
// enough puts the parts with a `side` (the reviewers, assignees, labels, …) in a right column, as GitHub does, which
// stays in view as the left one scrolls.
import { ExternalLink, Pencil, RefreshCw } from "lucide-react";
import { useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { cn, RelativeTime, useDaemonReady, useNow, useRequest, type WorktreeViewProps } from "@gasho/plugin-sdk";
import type { GitHubItemDetail, GitHubKind, WorktreeItems } from "../../types.ts";
import { readOp, useFreshReload } from "../daemon.ts";
import { itemsTarget, OfflineContext, useRefreshOptions } from "../tabs.ts";
import { Alert } from "../ui/alert.tsx";
import { Button, buttonClass } from "../ui/button.tsx";
import { INPUT, isComposing, useComposingEscape } from "../ui/input.ts";
import { Skeleton, SkeletonText } from "../ui/skeleton.tsx";
import { AnimatedTabs } from "../ui/tabs.tsx";
import { ToastProvider } from "../ui/toast.tsx";
import { ItemProvider, useChanges, useChosenTab, useDraft, useItem, type Where } from "./context.tsx";
import { refParam, worktreeRepo } from "./open.ts";
import { ItemPalette } from "./palette.tsx";
import { partsOf, type ItemSection, type ItemTab } from "./parts.ts";
import { Rows, SideRows } from "./row.tsx";
import { StateBadge } from "./state-badge.tsx";

const TABS = partsOf(import.meta.glob<{ default: ItemTab }>("./tabs/*.tsx", { eager: true }));
const SECTIONS = partsOf(import.meta.glob<{ default: ItemSection }>("./sections/*.tsx", { eager: true }));

const NAME: Record<GitHubKind, string> = { issues: "Issue", pulls: "Pull request" };

/**
 * The width (in rem) from which the screen has two columns: the right one 18rem, and the left one at least 41rem, not
 * much narrower than the one column (max-w-3xl, 48rem with its padding), for the files' diffs and the merge's box.
 */
const WIDE_REM = 64;

/** Whether `frame`, the width the screen may take, is WIDE_REM or more: measured before the browser paints. */
function useWide(frame: RefObject<HTMLElement | null>): boolean {
  const [wide, setWide] = useState(false);
  useLayoutEffect(() => {
    const el = frame.current;
    if (!el) return;
    const measure = () => {
      const rem = parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
      setWide(el.getBoundingClientRect().width >= WIDE_REM * rem);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  return wide;
}

/** The nearest ancestor of `el` a sticky `el` stays in view of: one that scrolls, or clips what overflows it. */
function scrollParent(el: HTMLElement): HTMLElement | undefined {
  for (let p = el.parentElement; p && p !== document.body; p = p.parentElement) {
    const { overflowX, overflowY } = getComputedStyle(p);
    if ([overflowX, overflowY].some((o) => /^(auto|scroll|hidden|overlay)$/.test(o))) return p;
  }
  return undefined;
}

/**
 * The height (in px) of what scrolls the screen around `el`: in Gasho, the box under the worktree's tabs; without one,
 * the window. Measured again as it changes.
 */
function useScrollportHeight(el: RefObject<HTMLElement | null>): number | undefined {
  const [height, setHeight] = useState<number>();
  useLayoutEffect(() => {
    if (!el.current) return;
    const scroller = scrollParent(el.current);
    const measure = () => setHeight((scroller ?? document.documentElement).clientHeight);
    measure();
    if (!scroller) {
      window.addEventListener("resize", measure);
      return () => window.removeEventListener("resize", measure);
    }
    const observer = new ResizeObserver(measure);
    observer.observe(scroller);
    return () => observer.disconnect();
  }, [el]);
  return height;
}

export function ItemView(props: WorktreeViewProps) {
  useComposingEscape();
  // Gasho keeps one view per worktree, so moving to another number only changes params: the key makes the screen anew,
  // and nothing typed or asked for one number (a title, a merge's confirmation) shows on another.
  const { kind, number, ref } = props.params;
  return (
    <ToastProvider>
      <ItemScreen key={`${kind ?? ""}:${ref ?? `#${number}`}`} {...props} />
    </ToastProvider>
  );
}

function ItemScreen({ machine, worktree, params }: WorktreeViewProps) {
  // Without a kind (a #number of a text), it is read as an issue, and shown as the kind it is.
  const asked: GitHubKind = params.kind === "pulls" ? "pulls" : "issues";
  // Another repository's number comes as ref (open.ts); without it, the worktree's repository's.
  const ref = params.ref === undefined ? undefined : refParam(params.ref);
  const number = params.ref === undefined ? Number(params.number) : (ref?.number ?? NaN);
  const valid = Number.isInteger(number) && number >= 1 && number <= 1e9;
  const daemon = useDaemonReady(machine.id);
  // Right after its working server comes back, Gasho sends the worktree without its GitHub repository for a few seconds:
  // the one known before stays, so that the screen (and what is typed on it) does not go away meanwhile.
  const lastGithub = useRef(worktree.github);
  if (worktree.github) lastGithub.current = worktree.github;
  const github = worktree.github ?? lastGithub.current;
  const repo = params.ref === undefined ? github && worktreeRepo({ github }) : ref?.repo;
  const clock = useNow(60_000);
  const options = useRefreshOptions();
  const r = useRequest<GitHubItemDetail>(daemon.ready && repo && valid ? readOp(machine.id, "item", { repo, kind: asked, number }) : undefined, options);
  // While the daemon part is not ready (the working server offline for a while), nothing is read and r.data is none: the
  // item read before stays on the screen, and with it what is being typed.
  const last = useRef<GitHubItemDetail>(undefined);
  if (r.data?.number === number) last.current = r.data;
  const item = last.current;
  // A link or a typed number may name a pull request as an issue or the other way round: the daemon part reads it as
  // the kind it is, and the changes go to that kind.
  const kind = item?.kind ?? asked;
  const where: Where | undefined = repo && valid ? { repo, kind, number } : undefined;
  // The worktree's tabs show the title and the state: they are read again after a change too.
  const tabs = useRequest<WorktreeItems>(itemsTarget(machine.id, worktree, daemon.ready), options);
  const changes = useChanges(machine.id, where, () => {
    r.reload();
    tabs.reload();
  });
  const reload = useFreshReload(machine.id, repo, changes.changed);
  // Not before the read: what GitHub changed since the clock last ticked would read as "in 1 minute".
  const now = Math.max(clock, r.at ?? 0);
  const url = item?.url ?? (repo && valid ? `https://github.com/${repo}/${kind === "issues" ? "issues" : "pull"}/${number}` : undefined);
  const frame = useRef<HTMLDivElement>(null);
  const wide = useWide(frame);

  return (
    <div ref={frame}>
      <div className={cn("mx-auto space-y-4 px-4 py-5 md:px-6", wide ? "max-w-7xl" : "max-w-3xl")}>
        <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground">
          <span>
            {NAME[kind]} #{valid ? number : "?"} · {repo ?? "GitHub のリポジトリがありません"}
          </span>
          <div className="flex items-center gap-1.5">
            {url && (
              <a href={url} target="_blank" rel="noreferrer" className={buttonClass("ghost", "xs")}>
                GitHub <ExternalLink />
              </a>
            )}
            <Button variant="ghost" size="icon" onClick={reload} disabled={r.loading || !where || !daemon.ready} aria-label="再読み込み" title="再読み込み">
              <RefreshCw className={cn(r.loading && "animate-spin")} />
            </Button>
          </div>
        </div>

        {!valid && <Alert tone="danger">番号が正しくありません。</Alert>}
        {!repo && valid && <Alert>この worktree のリポジトリは GitHub にありません。</Alert>}
        {repo && !daemon.ready && <Alert tone="warning">{daemon.reason ?? `${machine.name} で github-implement の daemon の部分が動いていません。`}</Alert>}
        {r.error && (
          <Alert
            tone="danger"
            action={
              <Button size="xs" onClick={reload} isLoading={r.loading}>
                読み直す
              </Button>
            }
          >
            {r.error}
          </Alert>
        )}
        {item && params.kind !== undefined && item.kind !== asked && (
          <Alert>
            #{number} は {NAME[item.kind]} なので、{NAME[item.kind]} として出しています。
          </Alert>
        )}
        {!item && r.loading && <DetailSkeleton />}
        {item && where && (
          <OfflineContext.Provider value={!daemon.ready}>
            <ItemProvider value={{ machine: machine.id, machineInfo: machine, worktree, params, where, item, now, busy: changes.busy, run: changes.run, revision: changes.revision, reload }}>
              <Detail wide={wide} />
              <ItemPalette worktree={worktree} />
            </ItemProvider>
          </OfflineContext.Provider>
        )}
        {r.at && <p className="text-xs text-muted-foreground">{new Date(r.at).toLocaleTimeString("ja-JP", { hour: "2-digit", minute: "2-digit", second: "2-digit" })} に読み込み</p>}
      </div>
    </div>
  );
}

function DetailSkeleton() {
  return (
    <div role="status" aria-label="読み込み中" className="space-y-4">
      <Skeleton className="h-6 w-2/3" />
      <div className="flex gap-2">
        <Skeleton className="h-6 w-20 rounded-full" />
        <Skeleton className="h-6 w-40 rounded-full" />
      </div>
      <Skeleton className="h-9 w-72 rounded-lg" />
      <div className="rounded-xl border border-border p-3">
        <SkeletonText lines={4} />
      </div>
    </div>
  );
}

/**
 * One column, or two on a wide screen: the parts with a `side` go to the right column. The left column is the same
 * element in both, and a part keeps its key (its place in SECTIONS), so that crossing the width keeps the tabs, and
 * what a part of the left column holds, as they were.
 */
function Detail({ wide }: { wide: boolean }) {
  const { item, now } = useItem();
  const tabs = TABS.filter((t) => t.kinds.includes(item.kind));
  const [chosen, choose] = useChosenTab(tabs.map((t) => t.id));
  const tab = tabs.find((t) => t.id === chosen);
  const sections = SECTIONS.filter((s) => s.kinds.includes(item.kind));
  const main = wide ? sections.filter((s) => s.side === undefined) : sections;
  const side = wide ? sections.filter((s) => s.side !== undefined).sort((a, b) => (a.side ?? 0) - (b.side ?? 0)) : [];
  const view = (s: ItemSection) => <s.View key={SECTIONS.indexOf(s)} />;
  const at = (place: ItemSection["place"]) => main.filter((s) => s.place === place).map(view);
  return (
    <div className={cn(wide && "grid grid-cols-[minmax(0,1fr)_18rem] items-start gap-8")}>
      <div className="min-w-0 space-y-4">
        <div className="space-y-2">
          <Title />
          <div className="flex flex-wrap items-center gap-x-2.5 gap-y-2 text-xs text-muted-foreground">
            <StateBadge item={item} />
            <span>
              {item.author ?? "不明"} が<RelativeTime at={item.createdAt} now={now} />
              に作成
            </span>
            <span>
              更新 <RelativeTime at={item.updatedAt} now={now} />
            </span>
            <div className="ml-auto flex flex-wrap items-center justify-end gap-1.5">{at("actions")}</div>
          </div>
        </div>
        <Rows>{at("row")}</Rows>
        {at(undefined)}
        {tab && (
          <AnimatedTabs
            label={`${NAME[item.kind]} #${item.number} の内容`}
            tabs={tabs.map((t) => {
              const Icon = t.icon;
              const badge = t.badge?.(item);
              return { id: t.id, label: t.label, ...(Icon ? { icon: <Icon /> } : {}), ...(badge !== undefined ? { badge } : {}) };
            })}
            value={tab.id}
            onChange={choose}
          >
            <tab.View />
          </AnimatedTabs>
        )}
      </div>
      {wide && <Side>{side.map(view)}</Side>}
    </div>
  );
}

/**
 * The right column: it stays in view as the left one scrolls, its parts 1.25rem below the top of what scrolls the
 * screen (top-4 and p-1), as the screen's own padding. It is no taller than leaves the same gap at the bottom, so a
 * longer one scrolls by itself down to its last part. The padding, taken back by the margin, keeps the focus rings of
 * the parts at its edges inside what its scrolling clips.
 */
function Side({ children }: { children: ReactNode }) {
  const ref = useRef<HTMLElement>(null);
  const height = useScrollportHeight(ref);
  return (
    <aside
      ref={ref}
      aria-label="担当・ラベルなど"
      className="sticky top-4 -m-1 overflow-y-auto p-1"
      style={height === undefined ? undefined : { maxHeight: `calc(${height}px - 2rem)` }}
    >
      <SideRows>{children}</SideRows>
    </aside>
  );
}

function Title() {
  const { item, where, busy, run } = useItem();
  // What is typed, and GitHub's title when the edit started: the daemon part refuses to save over another one. `over`:
  // the title a save replaced, which the item read before the save still shows until it is read again.
  const [edit, setEdit] = useDraft<{ draft: string; from: string; over?: string }>("title");
  if (edit === undefined) {
    return (
      <div className="flex items-start gap-2">
        <h2 className="min-w-0 flex-1 text-lg leading-snug font-semibold break-words">{item.title}</h2>
        <Button variant="ghost" size="icon" onClick={() => setEdit({ draft: item.title, from: item.title })} aria-label="題を変える" title="題を変える">
          <Pencil />
        </Button>
      </div>
    );
  }
  const { draft, from } = edit;
  const changed = from !== item.title && edit.over !== item.title;
  // `base`: GitHub's title the draft is saved over.
  const save = async (base: string) => {
    const sent = draft;
    const ok = await run({
      id: "title",
      op: "edit",
      params: { title: sent, was: { title: base } },
      summary: `#${where.number} の題を変える`,
      done: "題を変えました",
      undo: { op: "edit", params: { title: base }, summary: `#${where.number} の題を戻す` },
    });
    // A title changed while it was being saved stays in the box, to be saved again over the one just saved.
    if (ok) setEdit((e) => (!e || e.draft === sent ? undefined : { ...e, from: sent, over: base }));
  };
  return (
    <div className="space-y-2">
      <input
        autoFocus
        value={draft}
        onChange={(e) => setEdit({ ...edit, draft: e.target.value })}
        onKeyDown={(e) => {
          // Not while it is being saved, as "やめる": the title typed would go if the save then failed.
          if (e.key === "Escape" && !isComposing(e) && busy !== "title") {
            e.preventDefault();
            setEdit(undefined);
          }
        }}
        aria-label="題"
        className={INPUT}
        maxLength={256}
      />
      {changed && (
        <Alert tone="warning">
          <p>
            編集を始めたあとに、GitHub で題が「<span className="break-words">{item.title}</span>」に変わりました。このまま保存すると、その変更は消えます。
          </p>
          <div className="mt-2 flex flex-wrap gap-2">
            <Button size="xs" onClick={() => setEdit({ draft: item.title, from: item.title })} disabled={busy !== undefined}>
              今の題から書き直す
            </Button>
            <Button size="xs" onClick={() => void save(item.title)} disabled={busy !== undefined || !draft.trim() || draft === item.title}>
              自分の題で上書きする
            </Button>
          </div>
        </Alert>
      )}
      <div className="flex gap-2">
        <Button variant="primary" onClick={() => void save(from)} isLoading={busy === "title"} loadingText="保存しています…" disabled={busy !== undefined || changed || !draft.trim() || draft === item.title}>
          保存する
        </Button>
        <Button onClick={() => setEdit(undefined)} disabled={busy === "title"}>
          やめる
        </Button>
      </div>
    </div>
  );
}
