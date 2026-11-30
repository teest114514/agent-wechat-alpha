import { ACCOUNT, SPARE } from "./accounts.mjs";
import { desktopBridge, DESKTOP_PERFORMANCE, LEFTOVER_HUB_SETTINGS } from "./desktop.mjs";

const automationTitle = "MCP, keyword forwarding and scheduled summaries";
const openAutomation = async (page) => {
  await page.getByRole("button", { name: automationTitle }).click();
  return page.getByRole("dialog", { name: automationTitle });
};

async function prepareAutomation({ page, world }) {
  const routes = "**/v1/accounts/*";
  const emptyPage = (items) => ({ items, nextCursor: null, asOfEventCursor: "0" });
  const rule = {
    id: "weekly-report", name: "Trip report", enabled: true, timezone: "Asia/Shanghai",
    schedule: "weekly", timeHhmm: "21:00", weekday: 2, hours: 24, windowKind: "previous_cycle",
    autoSend: false, sources: [world.group], recipients: ["filehelper"], focus: "Travel plans",
    combined: true, nextAt: 0, updatedAt: "",
  };
  const job = {
    id: "summary-preview", ruleId: rule.id, ruleName: rule.name, state: "completed", preview: true,
    windowStart: 1700000000, windowEnd: 1700000900, messageCount: 3,
    summaryText: "Mei can take her car on Saturday.", deliveryStatus: "none",
    createdAt: 1700000900, updatedAt: "", deliveries: [],
  };
  let recent = [job];
  const model = { baseUrl: "https://model.example.test", model: "scene-model", apiKeySet: true, updatedAt: "" };
  await page.route(`${routes}/mcp/settings`, (route) => route.fulfill({ json: {
    accountId: ACCOUNT.id, enabled: true, writesEnabled: false, remoteEnabled: true,
    localToken: "scene-local-token", localEndpoint: "http://127.0.0.1:3000/mcp",
    remoteToken: "scene-remote-token", remoteOrigin: "https://mcp.example.test",
    remoteEndpoint: "https://mcp.example.test/mcp", tools: [{ name: "wechat_threads", description: "List chats" }],
  } }));
  await page.route(`${routes}/mcp/test`, (route) => {
    const { target, remoteOrigin } = route.request().postDataJSON();
    return route.fulfill({ json: {
      ok: true, target, endpoint: target === "remote" ? `${remoteOrigin}/mcp` : "http://127.0.0.1:3000/mcp",
      latencyMs: 18, ...(target === "remote" ? { httpStatus: 200 } : {}), protocolVersion: "2025-06-18",
      toolCount: 1, writesEnabled: false, steps: [{ name: "initialize", ok: true, detail: "2025-06-18" }],
    } });
  });
  await page.route(`${routes}/contacts?*`, (route) =>
    new URL(route.request().url()).searchParams.get("query") === "remote_alias"
      ? route.fulfill({ json: emptyPage([{
          id: "scene_remote", username: "scene_remote", displayName: "Book club", remark: "Book club",
          nickname: "Remote Nickname", alias: "remote_alias", relation: "friend",
        }]) }) : route.continue());
  await page.route(`${routes}/keyword-push/config`, (route) => route.fulfill({ json: { config: {
    paused: true, keywords: "trip", keywordMode: "text", notifyMode: "native_wechat", nativeTargets: "filehelper",
    postUrl: "", beforeCount: 0, afterCount: 0, forwardAll: false, forwardContacts: "", forwardChatrooms: "",
    effectiveAt: 0, updatedAt: "",
  }, chatlogHasHook: false } }));
  await page.route(`${routes}/keyword-push/logs?*`, (route) => route.fulfill({ json: { items: [] } }));
  await page.route(`${routes}/scheduled-summaries?*`, (route) => route.fulfill({ json: {
    llm: model, rules: [rule], jobs: recent,
  } }));
  await page.route(`${routes}/scheduled-summaries/llm/test`, (route) => route.fulfill({ json: {
    ok: true, latencyMs: 22, endpoint: model.baseUrl + "/chat/completions", model: model.model, replyPreview: "OK",
  } }));
  await page.route(`${routes}/scheduled-summaries/jobs?*`, (route) => {
    const { searchParams } = new URL(route.request().url());
    if (route.request().method() === "DELETE") {
      const status = searchParams.get("deliveryStatus");
      const before = recent.length;
      recent = recent.filter((entry) => entry.deliveryStatus !== status);
      return route.fulfill({ json: { deletedCount: before - recent.length } });
    }
    const status = searchParams.get("deliveryStatus");
    return route.fulfill({ json: { items: recent.filter((entry) =>
      (!status || status === entry.deliveryStatus || (status === "sent" && entry.deliveryStatus === "submitted"))
      && (!searchParams.get("query") || entry.summaryText.includes(searchParams.get("query"))),
    ) } });
  });
  await page.route(`${routes}/scheduled-summaries/jobs/summary-test/send`, (route) => {
    const { recipients, isTest } = route.request().postDataJSON();
    const existing = recent[0];
    const result = { ...existing, deliveries: [
      ...(recipients ?? rule.recipients).map((recipientId, index) => ({
        id: existing.deliveries.length + index + 1, recipientId, isTest, status: "submitted", sentAt: 1700000900,
      })), ...existing.deliveries,
    ] };
    recent = [result, ...recent.slice(1)];
    return route.fulfill({ json: { job: result } });
  });
  await page.route(`${routes}/scheduled-summaries/rules/${rule.id}/run`, (route) => {
    const { preview, sendNow, recipients, isTest } = route.request().postDataJSON();
    const result = {
      ...job, id: "summary-test", preview, deliveryStatus: sendNow ? "submitted" : "none",
      deliveries: sendNow ? recipients.map((recipientId, index) => ({
        id: index + 1, recipientId, isTest, status: "submitted", sentAt: 1700000900,
      })) : [],
    };
    recent = [result, job];
    return route.fulfill({ json: { job: result } });
  });
}

export const createAlphaScenes = ({ standardWorld, FIXED_TIME }) => [
  {
    name: "desktop-wechat-profile-readiness",
    route: "login",
    description: "Local profiles show independent key readiness with setup, reacquisition and reuse actions; failed checks remain unknown.",
    viewports: ["desktop", "narrow"],
    setup: async () => ({}),
    prepare: ({ page, serverId }) => desktopBridge(page, {
      localSession: {
        status: { serverId, version: { backend: "native", target: "aarch64-apple-darwin", capabilities: [] } },
        accounts: [{ ...SPARE, authenticated: false }],
      },
    }),
    target: () => ({ account: SPARE.id }),
    ready: async ({ page, expect }) => {
      const ready = page.getByRole("listitem", { name: "wxid_ready_0002", exact: true });
      await expect(ready.getByText("Ready", { exact: true })).toBeVisible();
      await expect(page.getByRole("listitem", { name: "wxid_fixture_0001" }).getByText("Not prepared", { exact: true })).toBeVisible();
      await expect(page.getByRole("listitem", { name: "wxid_error_0003" }).getByText("Status unavailable", { exact: true })).toBeVisible();
      expect(await page.evaluate(() => window.sceneDesktopActions.filter(a => a.command === "desktop_capture_wechat_keys"))).toEqual([]);
    },
    verify: async ({ page, expect }) => {
      const ready = page.getByRole("listitem", { name: "wxid_ready_0002", exact: true });
      await ready.getByRole("button", { name: "重新获取" }).click();
      await expect(page.getByRole("heading", { name: "正在准备：wxid_ready_0002" })).toBeVisible();
      await page.getByRole("checkbox").check();
      await page.getByRole("listitem", { name: "wxid_fixture_0001" }).getByRole("button", { name: "开始获取", exact: true }).click();
      await expect(page.getByRole("heading", { name: "正在准备：wxid_fixture_0001" })).toBeVisible();
      await expect(page.getByRole("checkbox")).not.toBeChecked();
      // Reuse rechecks the selected prepared profile; neither opening flow starts capture.
      await ready.getByRole("button", { name: "使用此账号继续" }).click();
      await expect.poll(() => page.evaluate(() => window.sceneDesktopRequests)).toEqual([
        ["GET", "/v1/accounts"], ["POST", `/v1/accounts/${SPARE.id}/auth/login`],
      ]);
      expect(await page.evaluate(() => window.sceneDesktopActions.filter(a => a.command === "desktop_capture_wechat_keys"))).toEqual([]);
      const last = await page.evaluate(() => window.sceneDesktopActions.at(-1));
      expect(last.dataDir.endsWith("wxid_ready_0002")).toBe(true);
    },
  },
  {
    name: "desktop-wechat-preparation",
    route: "login",
    description: "An opt-in local macOS key capture shows verified database coverage and image-key readiness before native sign-in.",
    viewports: ["desktop", "narrow"],
    setup: async () => ({}),
    prepare: ({ page, serverId }) => desktopBridge(page, {
      localSession: {
        status: { serverId, version: { backend: "native", target: "aarch64-apple-darwin", capabilities: [] } },
        accounts: [{ ...SPARE, authenticated: false }],
      },
    }),
    target: () => ({ account: SPARE.id }),
    ready: async ({ page, expect }) => {
      await expect(page.getByRole("heading", { name: "Prepare local chat history" })).toBeVisible();
      const missing = page.getByRole("listitem", { name: "wxid_fixture_0001", exact: true });
      const ready = page.getByRole("listitem", { name: "wxid_ready_0002", exact: true });
      const unknown = page.getByRole("listitem", { name: "wxid_error_0003", exact: true });
      await expect(missing.getByText("Not prepared", { exact: true })).toBeVisible();
      await expect(ready.getByText("Ready", { exact: true })).toBeVisible();
      await expect(ready.getByRole("button", { name: "Acquire again" })).toBeEnabled();
      await expect(ready.getByRole("button", { name: "Use this account" })).toBeEnabled();
      await expect(unknown.getByText("Status unavailable", { exact: true })).toBeVisible();
      await expect(unknown.getByText("Not prepared", { exact: true })).toHaveCount(0);
      await missing.getByRole("button", { name: "Set up keys" }).click();
      const start = page.getByRole("button", { name: "Start local key capture" });
      await expect(start).toBeDisabled();
      await page.getByRole("checkbox").check();
      await start.click();
      await expect(page.getByRole("alert")).toContainText("Capture did not complete");
      await expect(page.getByRole("status")).toContainText("Candidate keys: 3");
      await expect(page.getByRole("status")).toContainText("none passed database page validation");
      await expect(page.getByRole("status")).toContainText("No candidate available to verify");
      await expect(page.getByRole("button", { name: "Skip preparation" })).toBeDisabled();
      await start.click();
      await expect(page.getByRole("status")).toContainText("5 / 5 verified");
      await expect(page.getByRole("status")).toContainText("sample verified");
      await expect(page.getByRole("button", { name: "Continue to AgentWechat sign-in" })).toBeEnabled();
      expect(await page.evaluate(() => window.sceneDesktopRequests)).toEqual([["GET", "/v1/accounts"]]);
    },
    verify: async ({ page, expect }) => {
      await expect(page.locator("html")).toHaveAttribute("lang", "zh-CN");
      await expect(page.getByRole("heading", { name: "准备本地聊天记录" })).toBeVisible();
      await expect(page.getByRole("status")).toContainText("已验证 5 / 5 个数据库");
      await expect(page.getByRole("status")).toContainText("图片密钥：样本验证通过");
      await expect(page.getByRole("status")).toContainText("候选密钥：3 个；盐值匹配：5 个数据库");
      await expect(page.getByRole("button", { name: "继续登录 AgentWechat" })).toBeEnabled();
      // After the capture, the only primary action is confirmation. It should
      // submit precisely one ordinary login and must not request any keys.
      await page.locator("button.continue-button").click();
      await expect.poll(() => page.evaluate(() => window.sceneDesktopRequests)).toEqual([
        ["GET", "/v1/accounts"],
        ["POST", `/v1/accounts/${SPARE.id}/auth/login`],
      ]);
    },
  },
  {
    name: "account-list-image-verification",
    route: "accounts",
    description: "A saved image key automatically verifies a newly available sample and updates readiness on the account picker without manual rechecking.",
    viewports: ["desktop", "narrow"],
    setup: async (sim) => { await sim.addAccount(ACCOUNT); await sim.signIn(ACCOUNT); return {}; },
    target: () => ({}),
    prepare: async ({ page }) => {
      let checks = 0;
      await page.route("**/v1/accounts/*/wcdb-sync/keys/status*", route => {
        checks++;
        return route.fulfill({ json: {
          platform: "macos", dataDir: "/fixture/wxid_ready",
          databaseKey: { present: true, verifiedDatabases: 22, totalDatabases: 22, keysFile: null },
          imageKey: { present: true, verified: checks > 1, method: "local", templateAvailable: checks > 1, updatedAt: null },
          guidance: [],
        } });
      });
    },
    ready: async ({ page, expect }) => {
      await expect(page.getByRole("heading", { name: "Choose an account" })).toBeVisible();
      await expect(page.getByText("Image key: saved, automatically verifying samples…")).toBeVisible();
      await expect(page.getByText("Partially ready", { exact: true })).toBeVisible();
    },
    verify: async ({ page, expect }) => {
      // No click: the pending-key watcher must obtain the next metadata snapshot.
      await expect(page.getByText("图片密钥：样本验证通过")).toBeVisible({ timeout: 20_000 });
      await expect(page.getByText("已准备", { exact: true })).toBeVisible();
      await expect(page.getByText("数据库密钥：已验证 22 / 22 个数据库")).toBeVisible();
    },
  },
  {
    name: "account-list",
    route: "accounts",
    description: "The account picker shows ready, missing and unavailable key preparation with per-account database coverage and image status.",
    viewports: ["desktop", "narrow"],
    setup: async (sim) => {
      await sim.addAccount(ACCOUNT);
      await sim.signIn(ACCOUNT);
      await sim.addAccount(SPARE);
      await sim.addAccount({ id: "unavailable", alias: "unavailable-profile" });
      return {};
    },
    target: () => ({}),
    prepare: async ({ page }) => {
      await page.route("**/v1/accounts/*/wcdb-sync/keys/status*", route => {
        const id = new URL(route.request().url()).pathname.split("/")[3];
        if (id === "unavailable") return route.fulfill({ status: 503, json: { error: { code: "unavailable" } } });
        const ready = id === ACCOUNT.id;
        return route.fulfill({ json: {
          platform: "macos", dataDir: ready ? "/fixture/wxid_ready" : null,
          databaseKey: { present: ready, verifiedDatabases: ready ? 18 : 0, totalDatabases: ready ? 18 : 22, keysFile: null },
          imageKey: { present: ready, verified: ready, method: ready ? "local" : null, templateAvailable: ready, updatedAt: null },
          guidance: [],
        } });
      });
    },
    ready: async ({ page, expect }) => {
      await expect(page.getByRole("heading", { name: "Choose an account" })).toBeVisible();
      await expect(page.getByText(SPARE.alias)).toBeVisible();
      await expect(page.getByText("Open chats")).toBeVisible();
      const ready = page.locator(`[data-account-id="${ACCOUNT.id}"]`);
      const missing = page.locator(`[data-account-id="${SPARE.id}"]`);
      const unknown = page.locator('[data-account-id="unavailable"]');
      await expect(ready.getByText("Ready", { exact: true })).toBeVisible();
      await expect(ready.getByText("Database coverage: 18 / 18 verified")).toBeVisible();
      await expect(ready.getByText("Image key: sample verified")).toBeVisible();
      await expect(missing.getByText("Not prepared", { exact: true })).toBeVisible();
      await expect(unknown.getByText("Status unavailable", { exact: true })).toBeVisible();
      await expect(unknown.getByText("Not prepared", { exact: true })).toHaveCount(0);
    },
    verify: async ({ page, expect }) => {
      const ready = page.locator(`[data-account-id="${ACCOUNT.id}"]`);
      await expect(ready.getByText("密钥准备情况")).toBeVisible();
      await expect(ready.getByText("已准备", { exact: true })).toBeVisible();
      await expect(ready.getByText("数据库密钥：已验证 18 / 18 个数据库")).toBeVisible();
      await ready.getByRole("button", { name: "重新检测" }).click();
      await expect(ready.getByText("已准备", { exact: true })).toBeVisible();
      await expect(page.locator(`[data-account-id="${SPARE.id}"]`).getByText("未准备", { exact: true })).toBeVisible();
    },
  },
  {
    name: "automation-mcp",
    route: "chats",
    description: "Separate local and remote MCP configuration with a connection test result.",
    viewports: ["desktop", "narrow"],
    setup: standardWorld,
    target: () => ({ account: ACCOUNT.id }),
    prepare: prepareAutomation,
    ready: async ({ page, expect }) => {
      const dialog = await openAutomation(page);
      await expect(dialog.getByRole("group", { name: /Local MCP/ })).toBeVisible();
    },
    actions: async ({ page, expect }) => {
      const dialog = page.getByRole("dialog", { name: automationTitle });
      const local = dialog.getByRole("group", { name: /Local MCP/ });
      const remote = dialog.getByRole("group", { name: /Remote MCP/ });
      await local.getByRole("button", { name: "Test local connection" }).click();
      await expect(local.getByRole("status")).toContainText("18 ms");
      await remote.getByLabel("Remote HTTPS origin").fill("https://alternate.example.test");
      await remote.getByRole("button", { name: "Test remote connection" }).click();
      await expect(remote.getByRole("status")).toContainText("HTTP 200");
      await expect(remote.getByRole("status")).toContainText("https://alternate.example.test/mcp");
      await remote.getByText("Show client JSON (includes token)").click();
      await expect(remote.locator("pre")).toContainText('"Authorization": "Bearer scene-remote-token"');
    },
  },
  {
    name: "automation-forwarding-picker",
    route: "chats",
    description: "Keyword forwarding with a contact found by a remote alias search and a group picker open.",
    viewports: ["desktop", "narrow"],
    setup: standardWorld,
    target: () => ({ account: ACCOUNT.id }),
    prepare: prepareAutomation,
    ready: async ({ page, expect }) => {
      const dialog = await openAutomation(page);
      await dialog.getByRole("button", { name: "Keyword forwarding" }).click();
      await expect(dialog.getByLabel("Specific contacts")).toBeVisible();
    },
    actions: async ({ page, expect }) => {
      const dialog = page.getByRole("dialog", { name: automationTitle });
      const contact = dialog.getByLabel("Specific contacts");
      await contact.fill("remote_alias");
      await dialog.getByRole("checkbox", { name: /Book club/ }).check();
      await expect(dialog.getByRole("button", { name: "Remove Book club (scene_remote)" })).toBeVisible();
      await contact.press("Escape");
      await expect(dialog.getByRole("group", { name: "Matching conversations" })).toHaveCount(0);
      await expect(dialog).toBeVisible();
      await contact.click();
      await page.mouse.click(2, 2);
      await expect(dialog.getByRole("group", { name: "Matching conversations" })).toHaveCount(0);
      await expect(dialog).toBeVisible();
      await dialog.getByLabel("Specific groups").fill("weekend");
      await expect(dialog.getByRole("checkbox", { name: /Weekend trip/ })).toBeVisible();
    },
  },
  {
    name: "automation-summary-history",
    route: "chats",
    description: "A scheduled summary preview and a test delivery to File Transfer, with history filters.",
    viewports: ["desktop", "narrow"],
    setup: standardWorld,
    target: () => ({ account: ACCOUNT.id }),
    prepare: prepareAutomation,
    ready: async ({ page, expect }) => {
      const dialog = await openAutomation(page);
      await dialog.getByRole("button", { name: "Scheduled summaries" }).click();
      await expect(dialog.getByLabel("Rule name")).toBeVisible();
    },
    actions: async ({ page, expect }) => {
      const dialog = page.getByRole("dialog", { name: automationTitle });
      await dialog.getByRole("button", { name: "Test model connection" }).click();
      await expect(dialog.getByRole("status")).toContainText("22 ms");
      await dialog.getByRole("button", { name: "Edit", exact: true }).click();
      await expect(dialog.getByLabel("Rule name")).toHaveValue("Trip report");
      await expect(dialog.getByLabel("Day of week")).toHaveValue("2");
      await dialog.locator("select:has(option[value=interval])").selectOption("interval", { timeout: 5000 });
      await expect(dialog.getByLabel("Hours between runs (1–168)")).toHaveValue("24");
      await dialog.getByRole("button", { name: "Cancel editing" }).click();
      await dialog.getByRole("button", { name: "Test send", exact: true }).click();
      const request = page.waitForRequest((req) => req.url().includes("/weekly-report/run") && req.method() === "POST");
      await dialog.getByRole("button", { name: "Confirm test send" }).click();
      expect((await request).postDataJSON()).toEqual({ preview: false, sendNow: true, recipients: ["filehelper"], isTest: true });
      await expect(dialog.getByText("Delivery attempts")).toBeVisible();
      const job = dialog.locator("article").filter({ hasText: "Delivery attempts" });
      await expect(job.getByText("Submitted", { exact: true }).first()).toBeVisible();
      await expect(job.getByText("文件传输助手", { exact: true })).toBeVisible();
      await expect(job.getByText("Mei can take her car on Saturday.", { exact: true })).toBeVisible();
      await dialog.getByLabel("Search history").fill("文件传输助手");
      await dialog.getByRole("button", { name: "Search / refresh" }).click();
      await expect(dialog.getByText("Delivery attempts")).toBeVisible();
      await expect(dialog.locator("article")).toHaveCount(1);
      await expect(dialog.getByRole("button", { name: "Clear history" })).toBeDisabled();

      await job.getByRole("button", { name: "Send to selected destinations…" }).click();
      const resend = page.waitForRequest((req) => req.url().endsWith("/summary-test/send") && req.method() === "POST");
      await job.getByRole("button", { name: "Confirm test send" }).click();
      expect((await resend).postDataJSON()).toEqual({ recipients: ["filehelper"], isTest: true });
      await expect(job.getByText("Test", { exact: true })).toHaveCount(2);

      const status = dialog.locator("select:has(option[value=sent])");
      await status.selectOption("none");
      await dialog.getByRole("button", { name: "Clear history" }).click();
      await expect(dialog.getByText(/Delete all history matching the selected rule/)).toBeVisible();
      const clear = page.waitForRequest((req) => req.method() === "DELETE" && req.url().includes("/scheduled-summaries/jobs?"));
      await dialog.getByRole("button", { name: "Confirm deletion" }).click();
      expect(new URL((await clear).url()).searchParams.get("deliveryStatus")).toBe("none");
      await expect(dialog.getByText("No matching history.")).toBeVisible();
      await status.selectOption("");
      await expect(job.getByText("Delivery attempts")).toBeVisible();
    },
  },
  {
    name: "composer-mention-picker",
    route: "chat",
    description: "A group member found by room name and WeChat alias in the composer mention picker.",
    viewports: ["desktop"],
    setup: standardWorld,
    target: (world) => ({ account: ACCOUNT.id, thread: world.group }),
    prepare: async ({ page, world }) => {
      await page.route(`**/v1/accounts/*/groups/${world.group.replace("@", "%40")}/members?*`, (route) =>
        route.fulfill({ json: { nextCursor: null, items: [{
          id: "sim_mei", username: "sim_mei", displayName: "Mei Chen", mentionName: "Mei Chen",
          roomDisplayName: "Trip coordinator", nickname: "Mei Chen", alias: "mei_trips",
        }] } }));
    },
    ready: async ({ page, expect }) => {
      await expect(page.getByRole("button", { name: "Mention someone" })).toBeEnabled();
    },
    actions: async ({ page, expect }) => {
      await page.getByRole("button", { name: "Mention someone" }).click();
      await page.getByRole("combobox", { name: "Search group members" }).fill("coordinator mei_trips");
      await expect(page.getByRole("option", { name: /Mei Chen.*Trip coordinator/ })).toBeVisible();
    },
  },
  {
    name: "group-mention-history",
    route: "chats",
    description: "Group mention history found by friendly group name and showing the sender’s name.",
    viewports: ["desktop", "narrow"],
    setup: standardWorld,
    target: () => ({ account: ACCOUNT.id }),
    prepare: async ({ page, world }) => {
      await page.route("**/v1/accounts/*/mentions?*", (route) => {
        const { searchParams } = new URL(route.request().url());
        const items = searchParams.has("query") ? [] : [{
          id: 1, threadId: world.group, senderId: "sim_mei", serverId: "1", mentionKind: "direct",
          summary: "Are you driving on Saturday?", createdAt: 1700000800, source: "agent",
        }];
        return route.fulfill({ json: { items, total: items.length, nextCursor: null } });
      });
    },
    ready: async ({ page, expect }) => {
      await page.getByRole("button", { name: "Group mention history" }).click();
      await expect(page.getByRole("dialog", { name: "Group mention history" }).getByText("From Mei Chen")).toBeVisible();
    },
    actions: async ({ page, expect, world }) => {
      const dialog = page.getByRole("dialog", { name: "Group mention history" });
      const request = page.waitForRequest((req) => new URL(req.url()).searchParams.get("threadId") === world.group);
      await dialog.getByPlaceholder("Group, sender, ID or message").fill("Weekend trip");
      await dialog.getByRole("button", { name: "Search", exact: true }).click();
      await request;
      await expect(dialog.locator("article").getByText("Weekend trip")).toBeVisible();
    },
  },
  {
    name: "wcdb-key-readiness",
    route: "chat",
    description: "The macOS sync guide shows partial database coverage and an image key awaiting a thumbnail after a local save.",
    viewports: ["desktop", "narrow"],
    setup: standardWorld,
    target: (world) => ({ account: ACCOUNT.id, thread: world.mei }),
    prepare: async ({ page }) => {
      const prefix = "**/v1/accounts/*/wcdb-sync";
      const dataDir = "/local/WeChat/fixture";
      const keysFile = "/local/all_keys.json";
      const imgKey = "synthetic-key-01";
      let saved = false;
      const readiness = () => ({
        platform: "macos", dataDir,
        databaseKey: { present: true, verifiedDatabases: 17, totalDatabases: 18, keysFile },
        imageKey: {
          present: saved, verified: false, method: saved ? "local" : null,
          templateAvailable: false, updatedAt: saved ? FIXED_TIME : null,
        },
        guidance: [],
      });
      await page.route(`${prefix}/status`, async route => {
        // Hold back the sync totals until key readiness is already visible.
        // A serial status → readiness waterfall cannot satisfy this fixture.
        await page.getByText("17 / 18 databases verified").waitFor({ timeout: 4000 });
        await route.fulfill({ json: {
          configured: true, enabled: true, running: true, nativeDataDir: dataDir, keysFile,
          pollIntervalMs: 1000, syncedMessages: 18, matchedCount: 18, nativeOnlyCount: 0,
          agentOnlyCount: 0, contentDiffCount: 0, lastSyncAt: FIXED_TIME,
        } });
      });
      await page.route(`${prefix}/discover`, route => route.fulfill({ json: {
        platform: "macos", dataDirs: [dataDir],
      } }));
      await page.route(`${prefix}/keys/status`, route => route.fulfill({ json: readiness() }));
      await page.route(`${prefix}/keys/image`, route => {
        const payload = route.request().postDataJSON();
        if (saved || route.request().method() !== "PUT" ||
            payload.imgKey !== imgKey || payload.xorKey !== 90 || payload.nativeDataDir !== dataDir) {
          throw Error("Invalid or duplicate local image key save");
        }
        saved = true;
        return route.fulfill({ json: readiness() });
      });
    },
    ready: async ({ page, expect }) => {
      const title = "macOS WCDB 4.x live sync";
      await page.getByRole("button", { name: title }).click();
      const guide = page.getByRole("region", { name: "Key readiness & setup guide" });
      await expect(guide.getByText("17 / 18 databases verified")).toBeVisible();
      await guide.getByText("Configure image key", { exact: true }).click();
      const keyInput = guide.getByLabel("Local image key", { exact: true });
      await keyInput.fill("synthetic-key-01");
      await guide.getByLabel("XOR byte (optional)").fill("0x5A");
      await guide.getByRole("button", { name: "Save & verify" }).click();
      await expect(guide.getByText("Needs sample", { exact: true })).toBeVisible();
      await expect(keyInput).toHaveValue("");
      await expect(guide.getByRole("button", { name: "Recheck" })).toBeEnabled();
    },
  },
  {
    name: "desktop-performance-rail",
    route: "chats",
    description: "The desktop sidebar opens performance monitoring directly, without going through Settings.",
    viewports: ["desktop", "narrow"],
    setup: standardWorld,
    target: () => ({ account: ACCOUNT.id }),
    prepare: ({ page, serverId }) => desktopBridge(page, {
      localSession: {
        status: { serverId, version: { backend: "native", target: "aarch64-apple-darwin", capabilities: [] } },
        proxy: true,
      },
      performance: DESKTOP_PERFORMANCE,
    }),
    ready: async ({ page, expect }) => {
      const entry = page.getByRole("navigation", { name: "Main navigation" })
        .getByRole("button", { name: "Performance monitor" });
      await expect(entry).toBeVisible();
    },
    actions: async ({ page, expect }) => {
      const entry = page.getByRole("button", { name: "Performance monitor", exact: true });
      const panel = page.getByRole("dialog", { name: "Performance monitor" });
      await entry.click();
      await expect(panel.getByRole("row", { name: /Local Hub: supplies chat/ })).toBeVisible();
      await page.keyboard.press("Escape");
      await expect(panel).toHaveCount(0);
      await expect(entry).toBeFocused();
      await entry.click();
      await expect(panel.getByRole("row", { name: /Project total/ })).toBeVisible();
      await expect(panel.getByText("6.34 s", { exact: true })).toBeVisible();
      await expect(panel.getByRole("row", { name: /WebKit networking/ })).toContainText("256 MiB");
      await expect(panel.getByRole("row", { name: /Measured total/ })).toContainText("416 MiB");
    },
    verify: async ({ page, expect }) => {
      const panel = page.getByRole("dialog", { name: "性能监控" });
      await expect(panel.getByText("应用启动耗时", { exact: true })).toBeVisible();
      await expect(panel.getByText("6.34 秒", { exact: true })).toBeVisible();
      await expect(panel.getByRole("heading", { name: "启动以来的 SSD 读写" })).toBeVisible();
      await expect(panel.getByRole("row", { name: /WebKit 网络进程/ })).toContainText("4 MiB");
      await expect(panel.getByRole("row", { name: /已采集合计/ })).toContainText("416 MiB");
    },
  },
  {
    name: "chatlog-discovery-status",
    route: "chats",
    description: "The history panel shows when the Chatlog file was found but does not match the selected account.",
    viewports: ["desktop"],
    setup: standardWorld,
    target: () => ({ account: ACCOUNT.id }),
    prepare: async ({ page }) => {
      let count = 0;
      await page.route("**/v1/accounts/*/wcdb-sync/discover", route => route.fulfill({ json: {
        platform: "macos",
        dataDirs: [],
        chatlogConfig: ++count === 1
          ? { found: false, accounts: [], state: "accountUnknown" }
          : { found: false, accounts: [], state: "noMatch", configPath: "/local/fixture/.chatlog/chatlog.json" },
      } }));
    },
    ready: async ({ page, expect }) => {
      await page.getByRole("button", { name: "macOS WCDB 4.x live sync" }).click();
      await expect(page.getByText("Chatlog configuration exists.", { exact: false })).toBeVisible();
      await page.getByRole("button", { name: "Check Chatlog again" }).click();
      await expect(page.getByText("Chatlog configuration found, but it does not contain a matching source for this account.")).toBeVisible();
      await expect(page.getByRole("button", { name: "Reuse default account and sync" })).toHaveCount(0);
    },
  },
  {
    name: "desktop-performance",
    route: "servers",
    description: "Local desktop and Hub process use, with allocated SSD blocks and file sizes by type.",
    viewports: ["desktop", "narrow"],
    setup: async () => ({}),
    prepare: ({ page }) => desktopBridge(page, {
      settings: {
        ...LEFTOVER_HUB_SETTINGS,
        localHubError: null,
        leftoverHub: false,
        localHubStatus: { state: "running", reason: null, leftover: false, portInUseByOther: false },
      },
      performance: DESKTOP_PERFORMANCE,
    }),
    target: () => ({}),
    ready: async ({ page, expect }) => {
      await expect(page.getByRole("heading", { name: "Welcome to AgentWechat" })).toBeVisible();
    },
    actions: async ({ page, expect }) => {
      await page.getByRole("button", { name: "Desktop settings" }).click();
      const monitor = page.locator("summary").filter({ hasText: "Performance monitor" });
      await monitor.click();
      await expect(page.getByRole("row", { name: /Local Hub: supplies chat/ })).toBeVisible();
      await expect(page.getByText("242 MiB")).toBeVisible();
      await expect(page.getByRole("row", { name: /Profile databases/ })).toContainText("900 MiB");
      await expect(page.getByRole("row", { name: /Profile databases/ })).toContainText("915 MiB");
      await expect(page.getByRole("row", { name: /Media and attachments/ })).toBeVisible();
      await page.getByRole("button", { name: "Scan again" }).click();
      await expect(page.getByRole("row", { name: /Project total/ })).toBeVisible();
    },
  },
];
