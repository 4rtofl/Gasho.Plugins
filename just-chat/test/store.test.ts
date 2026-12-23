// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fakeContext, loadDaemon } from "../../test/daemon.ts";
import type { ChatList, ChatWithDir } from "../src/types.ts";

const daemon = await loadDaemon("just-chat");

describe("just-chat daemon", () => {
  it("makes a chat with an empty folder of its own, and lists it with its folder, the newest first", async () => {
    const { ctx } = fakeContext();
    const first = (await daemon.call("create", { agent: "claude", model: "sonnet", effort: "low" }, ctx)) as ChatWithDir;
    assert.match(first.id, /^[0-9a-f-]{36}$/);
    assert.equal(first.cwd, path.join(ctx.dataDir, "chats", first.id));
    assert.deepEqual(fs.readdirSync(first.cwd), []);
    assert.equal(first.sessionId, undefined);
    assert.equal(first.title, undefined);
    assert.deepEqual([first.agent, first.model, first.effort], ["claude", "sonnet", "low"]);
    await new Promise((r) => setTimeout(r, 2));
    const second = (await daemon.call("create", { agent: "codex" }, ctx)) as ChatWithDir;
    const list = (await daemon.call("list", {}, ctx)) as ChatList;
    assert.deepEqual(
      list.chats.map((c) => c.id),
      [second.id, first.id],
    );
    // Kept in the dataDir: what names the chat and finds its session, nothing of the conversation.
    const kept = JSON.parse(fs.readFileSync(path.join(ctx.dataDir, "chats.json"), "utf8"));
    assert.deepEqual(Object.keys(kept.chats[0]).sort(), ["agent", "createdAt", "effort", "id", "model"]);
  });

  it("makes a chat of Antigravity", async () => {
    const { ctx } = fakeContext();
    const made = (await daemon.call("create", { agent: "antigravity" }, ctx)) as { agent: string };
    assert.equal(made.agent, "antigravity");
    assert.deepEqual(((await daemon.call("list", undefined, ctx)) as { chats: { agent: string }[] }).chats.map((c) => c.agent), ["antigravity"]);
  });

  it("lists nothing before the first chat", async () => {
    const { ctx } = fakeContext();
    assert.deepEqual(await daemon.call("list", undefined, ctx), { chats: [] });
  });

  it("refuses an agent, a model or an effort it does not know", async () => {
    const { ctx } = fakeContext();
    await assert.rejects(daemon.call("create", { agent: "gemini" }, ctx), /Claude Code・Codex・Antigravity/);
    await assert.rejects(daemon.call("create", { agent: "claude", model: "gpt" }, ctx), /モデル/);
    await assert.rejects(daemon.call("create", { agent: "claude", effort: "huge" }, ctx), /effort/);
    await assert.rejects(daemon.call("create", "claude", ctx), /作り方/);
    assert.equal(fs.existsSync(path.join(ctx.dataDir, "chats")), false);
  });

  it("keeps the session of a chat, and opens the chat with it", async () => {
    const { ctx } = fakeContext();
    const chat = (await daemon.call("create", { agent: "claude" }, ctx)) as ChatWithDir;
    const attached = (await daemon.call("attach", { id: chat.id, sessionId: "0b8e7c1a-1111-4222-8333-944445555666" }, ctx)) as ChatWithDir;
    assert.equal(attached.sessionId, "0b8e7c1a-1111-4222-8333-944445555666");
    assert.deepEqual(await daemon.call("open", { id: chat.id }, ctx), attached);
    await assert.rejects(daemon.call("attach", { id: chat.id, sessionId: "../x" }, ctx), /セッションの ID/);
  });

  it("names a chat, and an empty name takes the name away", async () => {
    const { ctx } = fakeContext();
    const chat = (await daemon.call("create", { agent: "claude" }, ctx)) as ChatWithDir;
    const named = (await daemon.call("rename", { id: chat.id, title: "  旅行の\n計画  " }, ctx)) as ChatWithDir;
    assert.equal(named.title, "旅行の 計画");
    const long = (await daemon.call("rename", { id: chat.id, title: "あ".repeat(300) }, ctx)) as ChatWithDir;
    assert.equal(long.title, "あ".repeat(200));
    const unnamed = (await daemon.call("rename", { id: chat.id, title: " " }, ctx)) as ChatWithDir;
    assert.equal(unnamed.title, undefined);
  });

  it("removes a chat and its folder", async () => {
    const { ctx } = fakeContext();
    const chat = (await daemon.call("create", { agent: "claude" }, ctx)) as ChatWithDir;
    fs.writeFileSync(path.join(chat.cwd, "left.txt"), "x");
    assert.deepEqual(await daemon.call("remove", { id: chat.id }, ctx), { id: chat.id });
    assert.equal(fs.existsSync(chat.cwd), false);
    assert.deepEqual(await daemon.call("list", {}, ctx), { chats: [] });
    await assert.rejects(daemon.call("open", { id: chat.id }, ctx), /見つかりません/);
  });

  it("tells the other screens of a removal that began, and keeps no session for the chat meanwhile", async () => {
    const { ctx } = fakeContext();
    const chat = (await daemon.call("create", { agent: "claude" }, ctx)) as ChatWithDir;
    await daemon.call("attach", { id: chat.id, sessionId: "s1" }, ctx);
    const now = async () => ((await daemon.call("list", {}, ctx)) as ChatList).chats[0];
    assert.equal((await now())?.removing, undefined);

    await daemon.call("startRemove", { id: chat.id }, ctx);
    assert.equal((await now())?.removing, true);
    await assert.rejects(daemon.call("attach", { id: chat.id, sessionId: "s2" }, ctx), /削除の途中/);
    await assert.rejects(daemon.call("startRemove", { id: chat.id }, ctx), /削除の途中/);
    assert.equal((await now())?.sessionId, "s1");

    await daemon.call("remove", { id: chat.id }, ctx);
    assert.equal(await now(), undefined);
    await assert.rejects(daemon.call("startRemove", { id: chat.id }, ctx), /見つかりません/);
  });

  it("lets a chat be used and removed again once its removal was given up", async () => {
    const { ctx } = fakeContext();
    const chat = (await daemon.call("create", { agent: "claude" }, ctx)) as ChatWithDir;
    await daemon.call("startRemove", { id: chat.id }, ctx);
    await daemon.call("cancelRemove", { id: chat.id }, ctx);
    assert.deepEqual(await daemon.call("list", {}, ctx), { chats: [chat] });
    assert.equal(((await daemon.call("attach", { id: chat.id, sessionId: "s2" }, ctx)) as ChatWithDir).sessionId, "s2");
    await daemon.call("startRemove", { id: chat.id }, ctx);
    await daemon.call("remove", { id: chat.id }, ctx);
    assert.deepEqual(await daemon.call("list", {}, ctx), { chats: [] });
  });

  it("forgets after a minute a removal whose screen was closed", async () => {
    const { ctx } = fakeContext();
    const chat = (await daemon.call("create", { agent: "claude" }, ctx)) as ChatWithDir;
    await daemon.call("startRemove", { id: chat.id }, ctx);
    const file = path.join(ctx.dataDir, "chats.json");
    const began = (ms: number) => {
      const kept = JSON.parse(fs.readFileSync(file, "utf8"));
      kept.chats[0].removingAt = Date.now() - ms;
      fs.writeFileSync(file, JSON.stringify(kept));
    };
    // Longer than the Gasho server waits for a session to end (30 s).
    began(40_000);
    await assert.rejects(daemon.call("attach", { id: chat.id, sessionId: "s2" }, ctx), /削除の途中/);
    began(61_000);
    assert.deepEqual(await daemon.call("list", {}, ctx), { chats: [chat] });
    assert.equal(((await daemon.call("attach", { id: chat.id, sessionId: "s2" }, ctx)) as ChatWithDir).sessionId, "s2");
    await daemon.call("startRemove", { id: chat.id }, ctx);
  });

  it("takes no id that could name a folder outside dataDir/chats", async () => {
    const { ctx } = fakeContext();
    for (const id of ["..", "../chats.json", "", 3]) {
      await assert.rejects(daemon.call("remove", { id }, ctx), /チャットの ID/);
    }
  });

  it("loses no chat when several are made at once", async () => {
    const { ctx } = fakeContext();
    await Promise.all(Array.from({ length: 8 }, () => daemon.call("create", { agent: "claude" }, ctx)));
    assert.equal(((await daemon.call("list", {}, ctx)) as ChatList).chats.length, 8);
  });

  it("drops a line of the file that is not a chat, and tells when the file is no JSON", async () => {
    const { ctx } = fakeContext();
    const good = { id: "0b8e7c1a-1111-4222-8333-944445555666", agent: "codex", createdAt: 5, model: "nope", sessionId: "t-1" };
    fs.writeFileSync(path.join(ctx.dataDir, "chats.json"), JSON.stringify({ chats: [good, { id: "x", agent: "claude", createdAt: 1 }, null] }));
    assert.deepEqual(await daemon.call("list", {}, ctx), {
      chats: [{ id: good.id, agent: "codex", createdAt: 5, sessionId: "t-1", cwd: path.join(ctx.dataDir, "chats", good.id) }],
    });
    fs.writeFileSync(path.join(ctx.dataDir, "chats.json"), "{");
    await assert.rejects(daemon.call("list", {}, ctx), /JSON として読めません/);
  });
});
