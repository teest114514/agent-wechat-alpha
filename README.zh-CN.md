# Agent WeChat

[English](README.md) | 简体中文

## 📌 近期架构变更与影响范围（按时间倒序）

> 每次功能、架构或上游同步变动均按日期时间倒序置顶记录，方便快速掌握对 **macOS 桌面端（Tauri）**、**前端 UI**、**本地原生 Rust 后端（`wx`）** 等各层的影响范围与构建要求。

### 2026-12-11 13:45 — 新增 GitHub Actions 全平台安装包自动化构建工作流（`alpha-installers.yml`）

- **全平台桌面端自动打包（[alpha-installers.yml](.github/workflows/alpha-installers.yml)）**：
  - **触发机制**：支持在推送 `v*-alpha.*` tag 时自动触发，或通过 `workflow_dispatch` 手动指定 `platforms`（`all` / `primary` / `macos` / `windows` / `linux`）、目标 `release_tag` 与 `publish_release` 开关。
  - **覆盖目标与产物**：并行编译原生 `wx`、`@agent-wechat/shared`、`@agent-wechat/client-ui`、sidecar 媒体工具及 Tauri 桌面安装包，覆盖 **`macos-arm64`（Apple Silicon `.dmg`）**、**`windows-x64` / `windows-arm64`（NSIS `-setup.exe`）** 与 **`linux-x64` / `linux-arm64`（`.deb`，经 `validate-deb.mjs` 校验）**，并自动汇总 `SHA256SUMS.txt`、上传 Workflow Artifacts 与附加至对应 GitHub Draft/Pre-release。
  - **免签名密钥与兼容策略**：无需 Apple Developer / Azure Signing / Tauri Updater 私钥即可完整出包；macOS 采用 ad-hoc 签名并打包为标准 `.dmg`（首次开启若触发 Gatekeeper 可执行 `xattr -cr /Applications/AgentWechat.app`）；Windows NSIS 安装包提示 SmartScreen 时可选择“更多信息”→“仍要运行”；Linux `.deb` 可通过 `sudo apt install ./AgentWechat-*.deb` 安装。
  - **上游工作流隔离**：不修改上游 `.github/workflows/desktop.yml`、`native-release.yml` 等工作流文件（保持 `scripts/ci/cache-key.test.py` 通过），且继续禁用应用内自动更新器（`automatic_updates: false`）。

### 2026-12-11 13:34 — 同步上游 v4.5.0（`711c8aa4`）并准备 v4.5.0-alpha.1 预发行（`74c0e090`）

- **上游同步范围（`e8f24a3b` → `upstream/main` `711c8aa4`，含 `v4.5.0` `876a9cd4` 与 `#1223` i18n 同步）**：
  - **前端 UI 与工作区重构**：合入 Moments 朋友圈频道与 `wxmedia:` HTTP `206` Range 流式播放（`media-tickets`、`StreamingVideo`、`ProgressiveImage`、`ChatPhotoContent`）；新增 Favorites 收藏工作区（CDN/V2 缓存、富文本笔记、提示与折叠偏好持久化）；上线 Minimized Groups 折叠群聊、`ShellWorkspace`、`MomentComposerProvider`、`orderedThreads`/`foldedThreads` 会话排序与 `PullToRefreshIndicator`；同步新版 `ContactCard`、`ContactsSidebarList`、Labels 标签工作区及拆分后的 `GroupEditDialog`（含 `savedToContacts` 流程）。
  - **本地原生 Rust 后端与协议优化**：合入 `#1213`（`HeldControl`/`PinnedHandles` 控制句柄管理）、`#1218`（存储增长控制与 SQL 前缀查询优化）、`#1220`（`wx doctor` 存储裁剪与 `VACUUM` 维护）、`#1215`（`DelContact` 支持自动退出 `@chatroom`）、`#1192` 与 `#1188`（呼出拨号音与通话通知）、`#1223`（i18n 文案同步），对齐各包版本至 `4.5.0`。
- **Alpha 独有功能保留与融合优化**：
  - **扩展与实时能力完整保留**：保留 WCDB 实时同步/差异对比视图与跳转定位（`wcdb`、`revealExternal`）、`wechat-hub`、`/mcp` 服务端点、`chatlog` 扩展存储/摘要/撤回快照，以及 `ControlState` epochs/listeners 控制流保护（同步更新 `admission_tests.rs` Probe 2 锁机制，并为 `extensions_db.rs` 增加精准 `OpenOptions::new(` allowlist）。
  - **保持自动更新器禁用**：未恢复 `updates.rs` 与 `<DesktopUpdates />`，继续保持 `config.rs` 中 `automatic_updates: false`。
  - **UI 与状态融合**：`connection.ts` 并行保留 `openMediaPreview` 与 `mediaStreamUrl`；`contacts-sidebar-list.tsx` / `virtual-contact-list.tsx` 将 Alpha `VirtualizedContactList` 与 `matchesPeerQuery` 直接融合进上游 `ContactsSidebarList`；`group-settings-dialogs.tsx` 保留 `matchesPeerQuery` 与 `.peer-secondary` 副标题并修复 `announcementCharCount` 类型推导；`chat-sidebar.tsx` 与 `shell-workspace.tsx` 保留 `<alpha.RailSlots />`、`<alpha.PerformanceRailSlot />`、启动就绪门控、`useComposerFocus`、`reconcileContactCardSend` 及 `<alpha.Overlays />`；`media.tsx` 在 `useAssetPreview` 中内置 Alpha `buffered` 流式回退机制；`browser-cache.test.mjs` 完整保留事务批处理测试；重新生成 TS 类型与接口清单并更新 `code-size.baseline.json`（72 文件）与 `lint.baseline.json`。
- **Linux x86_64 全量验证与 macOS 限定提示**：
  - **已通过检查**：Native Rust（16 crates）`3,143 passed, 0 failed, 1 ignored` + `1` doc-test；Desktop Tauri `110 passed, 0 failed, 4 ignored`；Rust/Tauri `cargo fmt --check` 与 `cargo clippy --all-targets -- -D warnings` 均为 0 warnings；`shared` 与 `client-ui` 构建（2,361 模块）、`pnpm typecheck`（7/7）、`pnpm i18n check`、`i18n`（`27/27`）、`shared`（`100/100`）、`client-ui`（`764/764`）、`desktop`+`cli`（`69/69`）、`scripts/ci`（`98/98`）、`@agent-wechat/agent-wechat`（`530 passed, 1 skipped`）、`pnpm interfaces --check`、`pnpm code-size`（1,579 文件）与 `pnpm lint` 全部通过。
  - **macOS 平台限定项**：`packages/desktop/test/wechat-key-capture.test.py` 依赖 macOS `/usr/lib/system/libcommonCrypto.dylib`（Linux 下 `9 passed, 4 skipped, 2 errored`，脚本保持未改动）；Apple Silicon（`arm64`）`.dmg` 安装包需在本地 macOS 设备构建并上传至 GitHub Draft Pre-release `v4.5.0-alpha.1`（替代早期 Draft `v4.4.0-alpha.1`）。

### 2026-12-11 01:30 — 同步上游 v4.0.0–v4.4.0（`e8f24a3b`）并准备 v4.4.0-alpha.1 预发行（`7285ea51`）

- **上游同步范围（`v3.10.0` `e7c74cff` → `v4.4.0` `e8f24a3b`）**：
  - 合入上游 `v4.0.0`–`v4.4.0` 全部更新，包括转发聊天记录卡片与交互式查看器、逐项媒体与多选消息下载（`#940`/`#921`）、原生通话记录（type `50`，`#1160`）与拍一拍（`49/62`）、语音通话控制与振铃超时、朋友圈完整发布与富媒体类型/互动同步/分享封面/音乐卡片/a8key WebView 浏览、联系人星标/拉黑/标签与企微/无密钥编辑、群聊折叠（Minimized Groups）与群二维码/公告、转账/收款列表、收藏笔记增删改与冲突处理、结构化事件目录、`wechat-error`、模块化 `wechat-core` 句柄与前端 Biome 规范（要求 Node `>=24.22.1`）。
- **保留的 Alpha 独有功能与优化**：
  - 完整保留 WCDB 本地增量同步、密钥提取、Diff 叠加与 `revealExternal` 定位、`wechat-hub` 多账号中心、MCP `/mcp` 端点、`chatlog` 扩展存储/自动化规则/定时总结/撤回快照（含 `recall.snapshot_captured`）及 Alpha 侧边栏联系人面板；退役已被上游原生替代的本地 type `50` 通话记录与 `49/62` 拍一拍模拟实现。
  - 将 `wechat-store` 的 `CachedControl` 与上游 `Family::unchanged` 对齐，保留 `control_epochs` 与变更监听并消除多余 `PRAGMA data_version`/`user_version` 语句开销；在 `pats.rs` 撤回逻辑改用租约安全的 `profile_reader_owned`；同步更新 `native.generated.ts`、`sdk-route-parity`、接口清单及 `code-size`/`lint` 基线；桌面端继续移除自动更新模块（`automatic_updates: false`）。
- **影响范围**：macOS 桌面端（Tauri）、前端 UI（`client-ui`）、本地原生 Rust 后端（`wx` / `wechat-*`）、共享 SDK / CLI / 接口清单（构建与脚本运行需 Node `>=24.22.1`）。
- **验证与发布**：
  - 在 **Linux x86_64**（已安装 `ffmpeg 6.1.1`）完成全套编译与检查：`cargo fmt --check` 与 `cargo clippy -- -D warnings`（Native 16 crate 及桌面端 `src-tauri`）均 0 警告通过；Rust 单元测试通过（`wechat-store` 236、`wechat-profile` 302、`wechat-wcdb-sync` 40、`wechat-core` 1,064 passed / 1 ignored、`wechat-api` 164、`wechat-hub` 10 + 1 doc、其余 10 个 crate 1,148 + 3 doc、桌面端 `agent-wechat-desktop` 89 passed / 4 ignored）；`shared`/`client-ui` 构建、`pnpm typecheck`（7/7）、`pnpm interfaces --check`（16+1+2）、`pnpm code-size`、`pnpm lint`、`pnpm i18n check` 与各 JS/TS 测试套件（`i18n` 27、`shared` 95、`client-ui` 586、`desktop+cli` 68、`ci` 98、`openclaw/agent-wechat` 530 passed / 1 skipped）全部通过。
  - `python3 packages/desktop/test/wechat-key-capture.test.py` 在 Linux 下为 9 passed / 4 skipped / 2 errored（缺少 macOS `libcommonCrypto.dylib`），待在本地 Apple Silicon macOS 复核并完成 `.dmg` 打包后上传至 Draft 预发行版 [`v4.4.0-alpha.1`](https://github.com/teest114514/agent-wechat-alpha/releases/tag/v4.4.0-alpha.1)（App 与内置 `wx` 版本号为 `4.4.0`，仅 Apple Silicon、ad-hoc 签名、未经 Apple 公证、不含自动更新）。

### 2026-12-04 17:32 — 修复发送名片后当前会话不刷新（`8f5352b1`）

- **聊天界面**：从编辑器发送名片或通过分享对话框发送后，客户端会读取已保存的消息并就地显示。即使实时事件延迟，也不需要切换会话；读取只针对原账号和目标会话，不会重发。
- **验证与下载**：模拟测试确认未收到实时事件时名片仍会在原会话出现，发送请求只有一次。下载 [`v3.10.0-alpha.2`（macOS Apple Silicon）](https://github.com/teest114514/agent-wechat-alpha/releases/tag/v3.10.0-alpha.2)。App 和 `wx` 内部版本仍为 3.10.0；安装包未经 Apple 公证，请手动更新。

### 2026-12-04 16:52 — 同步上游至 `v3.10.0`（合并 `7357eba1`，上游 `e7c74cff`）

- **客户端与桌面端**：新增联系人名片交互、单条和批量消息转发（逐条或合并为聊天记录），联系人、群聊及群成员支持字母与拼音排序；保留 Alpha 的 WCDB 时间线与撤回快照。
- **原生后端与存储**：大文件支持 CDN 并行上传和下载，并改进失败重试；复用 SQLite 账户侧车连接。兼容旧 Alpha 数据库版本号与上游转发数据结构，未知结构仍会拒绝打开。
- **接口兼容性**：上游移除 9 个旧 HTTP 别名，涉及令牌、事件日志和登录操作；仍使用旧路径的集成需迁移。Alpha 的 WCDB 接口保留。
- **验证与发布**：通过 194 项存储测试、3 个模拟界面场景及 HTTP/UI 接口检查。macOS Apple Silicon 安装已核验；未验证真实账号或 Windows 运行。下载 [`v3.10.0-alpha.1`](https://github.com/teest114514/agent-wechat-alpha/releases/tag/v3.10.0-alpha.1)，仅适用于 Apple Silicon，使用 ad-hoc 签名、未经 Apple 公证；请手动下载，未提供 Alpha 自动更新包。

### 2026-12-02 18:04 — 降低突发同步时的 CPU 占用与磁盘写入（`1875c3fb`）

- **前端缓存（`packages/client-ui`）**：同一账号的连续同步更新在 50 毫秒内合并写入 IndexedDB。会话、联系人、消息和聊天状态只写有变化的记录；同步游标与数据在同一事务提交，避免写入失败后跳过未保存的更新。
- **原生 Rust 后端（`wechat-core`）**：处理撤回消息时复用写入前的资料快照；群成员资料完整时跳过旧名单读取，资料不全时只从当前账号补齐，减少重复复制快照的开销。
- **验证与发布**：在 Chromium 的 1,000 次合成更新中，IndexedDB 写事务由 1,000 次降至 9 次。修复已随 [`v3.8.0-alpha.2`（macOS Apple Silicon）](https://github.com/teest114514/agent-wechat-alpha/releases/tag/v3.8.0-alpha.2) 发布。

### 2026-12-02 15:04 — 同步上游 `v3.8.0`（`d407cde7`，跨越 `v3.6.0` / `v3.7.0` / `v3.8.0`）

- **前端通话与支付体验**：合入全新视频通话舞台 + 分屏聊天 + 可缩放独立浮窗（`#859`），以及转账/红包过期状态卡片与收款通知就地更新（`#847`）。
- **原生通话与表情**：合入 `call.watch` 视频观看控制、Vcodec1/H.264 协商与尺寸变化解码重启（`#844`）、每帧编码即发（`#852`）、可选共享时钟音画同步与音频漂移修复（`#863`），以及更多表情 CDN 域名、原生 `wxgf` 格式保留与游标分页修复（`#850` / `#855`）。
- **投影与 Alpha 保留**：在 `sync_projection.rs` 融合上游 `payments` 控制消息处理与本地扩展消息类型投影，完整保留 Alpha 全部扩展功能。

### 2026-11-30 20:42 — 同步上游 `v3.5.0`（`c718867d`）

- **全仓库与已上游化 PR 归零**：吸收上游 `v3.5.0`（含已合入的 `#808`、`#809`、`#811` 以及替代 `#810` 的 `#822`），将 `calls/native/media.rs`、`video_codec.rs`、`account_operations.rs`、`notification_sound.rs`、`media-outbox.ts` 归零对齐上游，并移除本地 `macos_fallback_notifications.rs`。
- **前端发送体验与通话稳定性**：合入上游 `#823`（发送中的文字与附件直接按最终气泡形态渲染并在加载历史期间保持可见）、视频通话开局上报 P2S、挂断期间忽略残留 PCM，以及空 WAL 已 checkpoint 时的存储启动修复。

### 2026-11-30 10:18 — 同步方案 A（macOS 事件驱动回退通知）及上游 PR #808/#810/#811 审查加固

- **macOS 桌面端（`packages/desktop/src-tauri`）**：落地事件驱动 `macos_fallback_notifications`（`objc2` `NSUserNotificationCenterDelegate` + 主线程投递 + 有界 64 条目标缓存 + 仅主 bundle 生效的 `bundleIdentifier` 回退钩子），移除 `mac-notification-sys` 阻塞等待线程与 500ms `NSTimer` 轮询，同时保留未打包 `tauri dev` 点击通知跳转会话/来电。
- **前端 UI（`packages/client-ui`）**：强化 `MediaOutbox` 已落库回执收敛逻辑，增加跨会话/跨账号 `threadId`/`accountId` 隔离、多消息部分确认保留及 `check()`/`watch()` 并发陈旧状态护栏，新增 19 组回归单测。
- **原生通话解码（`wechat-calls` / `wechat-core`）**：为 FFmpeg HEVC/H.264 2 线程解码显式添加 `-thread_type slice`，避免 `FF_THREAD_FRAME` 引入帧级延迟，并修正背景恢复间隔边界单测。

### 2026-11-30 — 同步上游 `v3.4.1`（`7a9290f9`）

- **全仓库**：采用 7 项已上游化的 PR，移除 13 处重复或过时的本地差异。
- **桌面端与 UI**：合入结构化 `MessageSummary` 卡片和振铃自览；拆分视频采集与编码，VideoToolbox 不可用时回退到软件编码；新增本地 Hub 退出检测与「设置 → 故障排查」控制。
- **原生后端与媒体**：合入 `mmbiz` 表情 CDN 兼容修复及失败下载续试；保留 Alpha 的 WCDB、截图、性能监控与本地预览扩展。

### 2026-11-29 09:37 — 清理 `wechat-store/src/call_actions.rs` 已废弃死代码并归零对齐 `v3.3.0`

#### 架构分层影响范围

| 架构层 | 影响程度 | 平台相关性 | 核心变化概要 |
| --- | --- | --- | --- |
| **原生 Rust 存储层（`wechat-store`）** | **低** | 跨平台守护进程 | 移除上游 `#745` 最终版已取消使用的 `Store::finish_unconfirmed_app_auth` 及其单测，使 `call_actions.rs` 与上游 `origin/main`（`v3.3.0`）实现 0 行差异 |
| **前端 UI / 桌面外壳 / CLI / 容器部署** | **无** | — | 均未改动 |

#### 各层具体改动与影响拆解

- **存储层清理（`packages/native-client-rust/crates/wechat-store/src/call_actions.rs`）**：回退至 `origin/main` 精确版本，通过 `wechat-store call_actions::` 单测与 `wechat-core --tests` 编译验证。

<details>
<summary><strong>2026-11-29 09:12 — 同步上游 <code>v3.3.0</code>（<code>65431954</code>）：合入 4 项上游 PR 维护者加固版及守护进程诊断/安装/媒体修复（<code>34aea5be</code>）</strong></summary>

- **全栈同步**：合并上游 `v3.3.0`（含已合入并加固的 `#745`–`#748`、`#769` `wx daemon doctor`、`#765` `wx daemon install`、`#760` 3 字节 `-shm`、`#775`/`#777` 媒体修复及 CLI 增强），重生成 `interfaces/http/*`，并更新本机 `/Applications/AgentWechat.app` 至 `3.3.0`。

</details>

<details>
<summary><strong>2026-11-28 11:51 — 提交上游 PR <code>#746</code>/<code>#747</code>/<code>#748</code> 并回补独立审查加固与回归测试（<code>72f1daf8</code>）</strong></summary>

- **音频/前端/桌面外壳（`wechat-audio`、`packages/client-ui/`、`packages/desktop/src-tauri/`）**：向上游提交 `#746`、`#747`、`#748`（与 `#745` 共 4 个 PR，现已全部合入 `v3.3.0`），并回补了 `PlaybackHandle::clear()` 立即静音、`open.onblocked` 3 秒超时等待、0 字节帧中断与 `refresh_local` 取消监听。

</details>

<details>
<summary><strong>2026-11-28 10:59 — 通话延迟优化提交上游 PR <code>#745</code> 并回补冷拨号 <code>AppAuth</code> 取消保护与回归测试（<code>35fbbc19</code>）</strong></summary>

- **通话核心与存储（`wechat-store`、`wechat-calls`、`wechat-core`、`interfaces/crates/`）**：新增 `Store::finish_unconfirmed_app_auth` 修复冷拨号响铃阶段 `AppAuth` 发送后失败阻断 `session.cancel` 的缺陷；`ensure_authenticated` 补齐阶段校验与 `auth_spent` 单次尝试守卫；同步 `interfaces/crates/wechat-protocol.txt`（`AppSession: Clone`）并新增 6 组回归测试；向上游提交 PR `#745` 并更新本机 `/Applications/AgentWechat.app`。

</details>

<details>
<summary><strong>2026-11-28 10:31 — 同步上游 <code>origin/main</code> 至 <code>53b9badc</code>（无头通话会话 CLI、纯语音静音信令、对端状态上报与 i18n/构建同步）（<code>ecffbe07</code>）</strong></summary>

- **通话核心与 CLI（`wechat-calls`、`wechat-core`、`wechat-api`、`wx`）**：合并上游 `#738`（`wx calls session`、单聊 `peer_status` 上报、纯语音单聊 `SwitchAV` 静音同步、挂断抗竞态、v4/v3 控制协议协商），并在 `native.rs` 无损保留本地 `AppSession` 缓存、延迟 `AppAuth` 与主叫响铃期 UDP 预连接优化。
- **多语言、文档与脚本（`packages/client-ui/`、`docs/`、`scripts/`）**：合并 `#742` 与 `#743`，所有已解耦模块均实现零冲突自动合并。

</details>

<details>
<summary><strong>2026-11-28 10:02 — 扩展库连接池复用与 WCDB 提及单事务批量写入优化（<code>905d63fd</code>）</strong></summary>

- **存储层（`wechat-store`、`wechat-wcdb-sync`）**：为 `agent/extensions.sqlite` 新增按账号复用的连接缓存（inode 校验 + 删除账号驱逐句柄）与尽早释放 `registry` 锁；新增单 `IMMEDIATE` 事务批量写入 `upsert_mention_records_batch`，128 条合成提及索引中位耗时 38.1 ms → 0.28 ms，含 checkpoint/fsync 49.5 ms → 4.2 ms，macOS 进程写入量 12.3 MiB → 268 KiB（-97.9%）。
- **macOS Sidecar**：重编并同步 ARM64 Release 版 `wx 3.2.1` sidecar，并更新本机 `/Applications/AgentWechat.app`。

</details>

<details>
<summary><strong>2026-11-28 09:49 — 一、二阶段上游代码深度解耦（独立扩展库、多语言/场景覆盖层、入口瘦身）（<code>aabc59f0</code>）</strong></summary>

- **存储层（`wechat-store`）**：将 `V016`~`V018` 共 9 张自研表迁入独立 `agent/extensions.sqlite`（附旧库无损只读迁移），`migrations/account/` 与 `interfaces/storage/account.txt` 100% 归零对齐 `origin/main`。
- **多语言、场景与前端入口（`packages/client-ui/`、`scripts/i18n/`）**：拆分 `locales/alpha.{en,zh-CN,zh-CN.meta}.json` 与 `scenes/alpha-scenes.mjs`，恢复 `desktop-updates.tsx` 并单行开关禁用；`main.tsx` 定制逻辑抽至 `src/alpha/`，差异从 1,060 行压至 158 行（-85%）。
- **后端与桌面入口（`wechat-api`、`packages/desktop/src-tauri/`）**：分别抽离 `alpha_ext.rs` 与 `alpha.rs`，`wechat-api/src/lib.rs`（493→76 行，-85%）与 `desktop/src-tauri/src/main.rs`（304→62 行，-80%）大幅瘦身。

</details>

<details>
<summary><strong>2026-11-28 00:57 — macOS 本地性能监控、回环媒体预览流、非阻塞密钥/历史就绪检测与本地缓存瘦身（<code>9b774930</code>）</strong></summary>

- **macOS 桌面客户端（`packages/desktop/src-tauri/`）**：新增只读性能监控（`performance.rs`，进程树/启动耗时/桌面+Hub+WebKit 磁盘读写/存储分布）、仅限 `127.0.0.1` 的无凭据媒体流式预览代理（`preview_http.rs` + `tauri.macos.conf.json`）及就绪检查限流/超时。
- **前端 UI 层（`packages/client-ui/`）**：新增侧边栏与设置性能监控面板、媒体缓存访问时间与文件分离、有界超时读队列（`bounded-read.ts`）、名片与视频号预览修复、Chatlog 发现状态展示。
- **原生 Rust 后端（`wechat-wcdb-sync`、`wechat-api`）**：`wcdb_mirror_state`（`user_version = 9`）与 `source_generation` 防跨源串扰、条件 `WHERE` 低写放大更新、`reconcile_now` 手动对账、`spawn_blocking` 异步解耦与就绪并发槽位。

</details>

<details>
<summary><strong>2026-11-27 18:55 — 登录前本机聊天记录与密钥准备流、账号选择卡实时密钥状态与 macOS 桌面发布（<code>50a3463b</code>）</strong></summary>

- **macOS 桌面客户端（`packages/desktop/src-tauri/`）**：新增登录前官方微信启动/引导/密钥准备与本地独立槽位管理（`wechat_capture.rs`、`wechat_key_capture.py`），并发布 `v3.2.1-alpha.1` macOS ARM64 `.dmg`。
- **前端 UI 层（`packages/client-ui/`）**：新增登录前历史与密钥准备引导页（`wechat-preparation.tsx`）、账号选择页卡片级数据库覆盖率与图片密钥实时状态（`account-key-status.tsx`、`account-key-readiness.ts`）与待验真自动轮询。
- **原生 Rust 后端（`wechat-wcdb-sync`）**：增强 `image_key.rs`、`keys.rs`、`readiness.rs` 的多槽位校验、独立账号绑定与样本验真能力。

</details>

<details>
<summary><strong>2026-11-27 17:01 — 本地数据库/图片密钥就绪检测、独立图片密钥保存验真与 macOS 引导状态面板（<code>bf10461a</code>）</strong></summary>

- **原生 Rust 后端（`wechat-wcdb-sync`、`wechat-api`、`interfaces/http/`、`docs/`）**：新增账号级独立图片密钥文件（`0600` `wcdb_image_key.json`）、只读逐库首屏覆盖率检测与 V4 Format 2 缩略图样本验真；新增 `GET /v1/accounts/{a}/wcdb-sync/keys/status` 与 `PUT /v1/accounts/{a}/wcdb-sync/keys/image`（仅 `admin` 权限），保存新密钥后自动失效 `media_cache`。
- **共享 SDK 与前端 UI（`packages/shared/`、`packages/client-ui/`）**：新增 `getWcdbKeyReadiness` / `saveWcdbImageKey`；在 WCDB 面板落地四步实时引导清单、数据库/图片密钥双状态卡片与掩码式本地图片密钥保存。
- **macOS Sidecar**：重编并同步 ARM64 Release 版 `wx 3.2.1` sidecar。

</details>

<details>
<summary><strong>2026-11-27 16:01 — 通话低延迟与流畅度优化、WCDB 同步/FTS5/速率、二进制视频 IPC、macOS 原生截图（<code>9e15c905</code>）</strong></summary>

- **macOS 桌面客户端（Tauri 外壳：`packages/desktop/src-tauri/`）**：通话音频预热与严格回收、并行 `AttachMedia`、设备切换移出 20ms 音频主循环、原始二进制视频帧 IPC 通道（`Channel<InvokeResponseBody::Raw>`）、帧节拍优化、新增 macOS 原生截图（`src/screenshot.rs`）、同步 ARM64 Release 版 `wx 3.2.1` sidecar。
- **前端 UI 层（`packages/client-ui/`、`packages/shared/`）**：对接二进制视频帧通道（带 JSON 降级）、移除预览弹窗重复 `refreshDevices()`、接入截图交互与 WCDB 同步状态/速率/差异展示。
- **本地原生 Rust 后端（`packages/native-client-rust/`）**：短链 `ShortLinkCache` 复用、`AppSession` 30 分钟缓存与冷启动 `AppAuth` 后置、主叫响铃期 UDP 中继预连接、CoreAudio 播放队列/重采样锁拆分、macOS VideoToolbox 硬件编码 + 单 FFmpeg 双输出 + 15 秒摄像头缓存 + 24fps 上限 + 双线程解码、WCDB 密钥/增量同步/FTS5/速率与 Profile 读取优化。

</details>

<details>
<summary><strong>2026-11-27 15:52 — 同步合并上游 origin/main 至 v3.2.1（<code>727d9cf6</code>）</strong></summary>

- **影响层**：原生 Rust 后端（`packages/native-client-rust/`）、依赖锁文件（`Cargo.lock`）、桌面端内嵌 `wx` sidecar。
- **主要变动**：无冲突合入上游 `v3.2.1`（`80704492`），包含入站视频 ARQ 重传（`#736`）、批量群刷新（`#737`）、运行时数据保留策略（`#730`）等底层改进，并重新编译同步 ARM64 `wx 3.2.1` sidecar。
- **未受影响**：本地自研扩展（WCDB 同步、通话优化、Chatlog/MCP）完整保留。

</details>

<details>
<summary><strong>2026-11-27 10:48 — 同步合并上游 origin/main 至 v3.2.0（<code>940393c6</code>）</strong></summary>

- **影响层**：原生 Rust 后端、前端 UI、桌面端与接口清单。
- **主要变动**：将本地 `dev` 分支同步至上游 `v3.2.0`（`10af95d8`）基线，对齐上游版本与依赖。

</details>

<details>
<summary><strong>2026-11-27 10:43 — 本地自研扩展基线归档（<code>06656dcf</code>）</strong></summary>

- **原生 Rust 后端（`wechat-wcdb-sync`、`wechat-api`、`wechat-core`、`wechat-store`）**：新增本地 WCDB 数据库解密与同步引擎、Chatlog 自动化路由、MCP 服务接口（`mcp.rs`）、定时推送与会话摘要（`push_summary.rs`），新增账号库迁移 `V016`~`V018` 并更新 `interfaces/`。
- **前端 UI 层（`packages/client-ui/`、`packages/shared/`）**：新增 WCDB 同步与差异面板、Chatlog 自动化面板、提及面板、联系人虚拟列表与快速多选器，更新中英文文案与类型定义。
- **桌面客户端（`packages/desktop/src-tauri/`）**：定制通知提示音逻辑（`notification_sound.rs`），移除桌面自动更新模块（`updates.rs` / `desktop-updates.tsx`）。

</details>

---

**面向人与 AI 智能体的开源微信客户端。**

使用另一款微信桌面客户端、直接在终端中操作，或连接你的 AI 智能体。你可以查看会话、交换媒体文件，并基于同一套 API 构建自己的工具。Agent WeChat 直接与微信通信；其 Daemon 无需官方应用保持运行。

[快速上手](#快速上手) · [文档](https://thisnick.github.io/agent-wechat/zh-cn/) · [OpenClaw](#openclaw) · [Alpha 下载（Apple Silicon）](https://github.com/teest114514/agent-wechat-alpha/releases) · [上游下载](https://github.com/thisnick/agent-wechat/releases)

## 效果演示

https://github.com/user-attachments/assets/969f95ef-c17a-4e22-bda0-ec9e08af4ad3

[观看 93 秒演示视频](https://www.youtube.com/watch?v=T5LgL4n1MOQ) ·
[下载演示视频](docs/public/demo/agent-wechat-demo.mp4)

这是与 Nick Bot 的一段对话：在手机上提问、收到语音回复，在桌面客户端中请求生成图片，然后在终端中保存结果。录屏展示的是本次演示所用的构建版本；当前的安装配置与平台状态请见下方链接。

### 桌面端界面

![Agent WeChat 桌面端展示来自 Nick Bot 的图片回复；其他会话已模糊处理](docs/public/demo/desktop.jpg)

### 微信语音通话

https://github.com/user-attachments/assets/764bc53f-cea2-4b3e-99a1-34fdcb43ec09

## 快速上手

### 桌面端应用

1. Apple Silicon 用户可从 [Alpha Releases](https://github.com/teest114514/agent-wechat-alpha/releases) 下载本分支的 macOS 安装包；其他平台请查看[上游发布](https://github.com/thisnick/agent-wechat/releases)。
2. 选择 **使用此设备** 以运行本地 Hub，或选择 **连接到其他 Hub**。
3. 添加微信 Profile，并按照手机上的提示完成登录。

应用内置聊天界面、原生 Hub 以及 `wx` CLI。安装包、系统要求、连接密钥和网络配置，请参阅[桌面端指南](https://thisnick.github.io/agent-wechat/zh-cn/setup/desktop/)。各平台的桌面端打包与安装后的验收情况有所不同；请根据你所用的版本，查看[平台验收状态](RELEASING.md#platform-release-candidate-acceptance)和发布说明。

### 终端与 API

使用 npm 安装原生 CLI，然后启动其 Daemon：

```bash
npm install -g @agent-wechat/cli
wx --json version
wx serve
```

请允许该软件包的安装脚本运行，以便下载并校验原生可执行文件。[其他安装方式](https://thisnick.github.io/agent-wechat/zh-cn/setup/install/)包括 pnpm、独立二进制文件和 Docker。如需进行语音和视频预处理，请在运行 Daemon 的主机上安装 FFmpeg 与 FFprobe；桌面应用已内置这两个组件。

如果你已有受支持的 **Linux 版微信** 官方 Profile，请先关闭官方应用并备份其文件，然后在另一个终端中运行：

```bash
wx auth login --official
wx accounts list
wx chats list
wx messages list filehelper --limit 5
```

Daemon 使用该 Profile 期间，请保持官方应用关闭。如需创建独立的新 Profile，请参阅[连接你的账号](https://thisnick.github.io/agent-wechat/zh-cn/setup/connect/)。新 Profile 不会获取你完整的旧聊天记录。如果有多个账号，请使用 `--account ID_OR_ALIAS` 选择其中一个。

连接成功后，即可查看会话并保存附件：

```bash
wx contacts find Alice
wx messages list CHAT_ID --limit 20
wx messages media CHAT_ID MESSAGE_ID --output ./saved-image.jpg
```

更多内容请参阅 [CLI 示例](https://thisnick.github.io/agent-wechat/zh-cn/use/cli/)、[API 文档](https://thisnick.github.io/agent-wechat/zh-cn/use/api/)和[部署方式](https://thisnick.github.io/agent-wechat/zh-cn/setup/run/)。

## 微信功能支持

| 领域 | 支持能力 |
| --- | --- |
| 会话 | 支持私聊与群聊；浏览和搜索本地保存的历史记录；查看未读数，并将会话标为已读。 |
| 消息 | 收发文本、图片、视频、文件和语音消息；接收企业微信用户发送的图片、视频、文件和表情，包括外部群中的消息；撤回符合条件的自己发送的消息，并显示收到的撤回通知。 |
| 图片与视频 | 预览并下载可用的画质版本，包括原图和原始视频；发送压缩图片或全分辨率原图，以及普通画质或原始画质的视频。 |
| 语音消息 | 播放收到的语音消息（包括超过 60 秒的语音），并将音频发送为原生语音消息。较长的音频可以拆分为多条语音消息；较长语音消息的播放验证仍不完整。 |
| 通话 | 在桌面应用中或通过 [`wx calls` CLI](https://thisnick.github.io/agent-wechat/zh-cn/reference/calls/) 拨打和接听一对一及群聊的语音与视频通话。在插件中启用通话功能后，[OpenClaw 插件](https://thisnick.github.io/agent-wechat/zh-cn/openclaw/calling/) 可以拨打和接听语音通话，但不支持视频。 |
| 富文本内容 | 查看引用消息、链接卡片元数据和合并转发的聊天记录，包括微信以单独下载方式发送的大型聊天记录。合并转发会转换为文本；其中嵌套的附件保留为占位符。无法下载的大型聊天记录会显示为不可用。 |
| 微信视频号 | 接收视频号卡片，查看封面、发布者、描述和时长，并下载视频号视频。 |
| 表情 | 接收表情，包括动态原图。将图片、GIF 和 MOV/MP4 片段保存为自定义表情；调整“我的表情”的顺序或移除其中的表情；浏览并添加符合条件的免费官方表情包，并将表情包导出为 GIF；从“我的表情”或已添加的表情包中发送表情。发送使用 GIF 原图；不支持付费表情包。 |
| @ 提醒 | 发送真实的群成员 @ 提醒，或在允许的情况下 @所有人；解析收到消息中的 @ 提醒元数据。 |
| 好友管理 | 通过微信号查找用户、发送和通过好友申请，以及删除联系人并保留聊天记录。可为联系人设置或清除备注，并为每位好友设置「仅聊天」「不让对方看我的朋友圈」和「不看对方的朋友圈」。 |
| 联系人与群聊 | 查找联系人和群聊，搜索群成员，读取群成员列表和头像，并刷新已保存的元数据。 |
| 群管理 | 在账号权限允许的范围内，创建、重命名和退出群聊，添加或移除成员，设置你在群内的昵称，清空群公告，以及设置消息免打扰。部分资料更新仍为局部更新。 |
| 会话管理 | 置顶或取消置顶受支持的会话；开启或关闭普通联系人和群聊的消息免打扰。 |
| 媒体存储 | 为每个账号配置自动下载，保存已校验的媒体文件，并查看传输进度和媒体不可用状态。 |
| 桌面端 | 会话搜索与会话分类、媒体查看、引用消息跳转、@ 选择器、表情选择器、带摄像头预览、画中画和全屏视频的语音与视频通话、可编辑备注和隐私设置的联系人名片、系统原生文件保存、托盘行为和系统通知，界面支持英文和简体中文。平台验收状态见上文。 |
| 自动化 | 使用 `wx` CLI 或经身份验证的 HTTP API；跟随可重放的事件流，并查看发送和下载任务。 |

媒体的可用性取决于接收来源、支持的格式和大小限制。搜索仅覆盖已保存的历史记录，不包含远端的全部历史。详见[消息类型](https://thisnick.github.io/agent-wechat/zh-cn/how-it-works/message-types/)、[媒体](https://thisnick.github.io/agent-wechat/zh-cn/use/media/)、[表情](https://thisnick.github.io/agent-wechat/zh-cn/use/stickers/)、[群聊](https://thisnick.github.io/agent-wechat/zh-cn/use/groups/)和[联系人与隐私](https://thisnick.github.io/agent-wechat/zh-cn/use/contacts/)。

## 使用现有的官方 Profile

Agent WeChat 可以**直接**读取现有的 Linux 版微信官方 Profile（无需迁移），并继续执行受支持的写入操作。它保留账号身份，并使用其中已保存的会话、联系人、群聊和媒体。

| Profile 数据 | 读取 | 写入 |
| --- | --- | --- |
| 消息 | 已保存的历史记录及受支持的富文本内容 | 新收到的消息和已被接受的外发消息；受支持的撤回更新 |
| 联系人 | 已保存的联系人、头像、好友申请记录和隐私设置 | 受支持的同步更新、好友申请记录、联系人删除，以及备注和隐私设置变更 |
| 群聊 | 群详情、成员列表、群名称和消息免打扰设置 | 受支持的同步字段和群操作结果；部分更新仍为局部更新 |
| 媒体 | 受支持的已缓存图片、视频、文件和语音消息 | 受支持的已下载或已发送缓存文件，以及对应的资源记录 |
| 会话状态 | 会话列表、未读状态、受支持的置顶和免打扰设置 | 受支持的已读状态、置顶和消息提醒更新 |
| 登录信息 | 受支持的已保存账号和设备信息（在微信接受的情况下） | 受支持的、已被接受的登录与路由信息更新 |

离线 Profile 命令可以在不启动 Daemon、不连接网络的情况下，借助保留源文件的快照和所需密钥，检视受支持的历史记录、联系人、群聊和媒体。

现有 Profile 的兼容性面向已识别的 Linux 版微信数据布局。未识别的文件会被保留，不受支持的数据库结构会被拒绝。官方搜索索引的通用维护、任意 Profile 迁移以及无缝切换回官方应用，目前尚未得到验证。复制、导入和导出流程仍属实验性功能。详见[原生 Profile 指南](packages/native-client-rust/README.md)。

## OpenClaw

使用 `@agent-wechat/agent-wechat` 插件将 AI 智能体接入微信：

```bash
openclaw plugins install @agent-wechat/agent-wechat
```

然后按照 [OpenClaw 配置指南](https://thisnick.github.io/agent-wechat/zh-cn/openclaw/setup/)选择账号、创建限定范围的 API 令牌，并设置智能体回复的对象。在完成配置之前，私聊和群聊均处于禁用状态。回复将使用已连接的微信账号发送。

| 功能 | 支持情况 |
| --- | --- |
| 私聊与群聊 | 接收允许的消息，并在同一微信会话中回复。 |
| 多模态输入 | 支持兼容视觉模型的图片；收到的文件、视频和语音消息会作为附件提供，并复制到沙箱中智能体的工作区；通过 OpenClaw 已配置的运行时进行语音转写。 |
| 多模态输出 | 文本、图片、视频、文件、表情和原生语音消息。普通音频可以保留为文件。 |
| 群聊上下文与 @ 提醒 | 按群设置行为；真实 @ 提醒触发；允许的未 @ 消息作为上下文；外发的成员 @ 提醒和 @所有人。 |
| 访问策略 | 私聊和群聊分别设置策略；发送者白名单；按群覆盖设置。 |
| 当前会话工具 | `wechat_history`、`wechat_search`、`wechat_message` 和 `wechat_media`，用于查询已保存的历史记录并获取已校验的附件。 |
| 可选的归档访问 | 当智能体工具策略授予权限时，`wechat_archive_*` 工具可以列出、搜索和读取账号内的所有会话。 |
| 消息操作 | `wechat_recall`；通过 `message.replyTo` 进行引用回复；通过 `wechat_send_share` 发送链接卡片。 |
| 表情 | 仅限所有者使用的 `wechat_stickers` 工具可以列出、预览、保存、排序和移除“我的表情”；消息工具的 `sticker` 操作可以发送“我的表情”中的表情。不提供官方表情包操作。 |
| 登录辅助 | `wechat_login` 可以查看登录状态、显示登录二维码、等待手机确认、断开连接、退出登录，或明确清除本地认证信息。 |
| 群信息 | `wechat_group_info` 在群主或管理员授权范围内，读取已缓存的群聊和群成员信息。不提供修改群信息的工具。 |
| 已读行为 | 可设置为在入站消息处理后、模型确认分发后标记已读，或从不标记。该操作会通过已读边界作用于整个会话。 |
| 托管与恢复 | 可使用外部 Daemon，或由插件托管；重启后保留事件进度；状态不确定的发送会报告以供人工审核，绝不会被盲目重发。 |

默认的历史记录和媒体工具仅限于当前会话。归档权限允许读取账号内的所有会话（包括来自其他渠道的会话），因此只应授予确实需要该访问范围的智能体。多模态理解与生成取决于你配置的模型和工具。详见[智能体工具](https://thisnick.github.io/agent-wechat/zh-cn/openclaw/tools/)、[访问策略](https://thisnick.github.io/agent-wechat/zh-cn/openclaw/access/)和[托管模式](https://thisnick.github.io/agent-wechat/zh-cn/openclaw/modes/)。

## 工作原理

```mermaid
flowchart LR
  Desktop[桌面客户端] --> API[HTTP API 与事件流]
  CLI[wx CLI] --> API
  Agents[OpenClaw 与自定义集成] --> API
  subgraph Host[你的设备或服务器]
    API --> Daemon[Agent WeChat Daemon]
    Daemon --> Profile[(微信 Profile：聊天记录、联系人、媒体)]
    Daemon --> Jobs[(凭据、任务、事件日志)]
  end
  Daemon <-->|微信协议| WeChat[微信服务器]
```

Rust 编写的 Daemon 负责账号、同步和媒体处理。各客户端共享经过身份验证的 API 和事件流。受支持的消息、联系人和群聊状态保存在微信 Profile 中；Daemon 则单独保存凭据、待处理工作和恢复记录。每个 Profile 由唯一的写入者独占。

桌面应用、CLI 和 OpenClaw 使用的同一套 API，同样可用于你自己的脚本、集成和客户端。请阅读[架构指南](https://thisnick.github.io/agent-wechat/zh-cn/how-it-works/architecture/)，了解各组件的边界与存储模型。

如需在不运行 Daemon 的情况下开发，可以使用发布在 crates.io 上的 [Rust 库](https://thisnick.github.io/agent-wechat/zh-cn/reference/rust-libraries/)，它们涵盖协议、Profile 和通话。`wechat-protocol` 可以不依赖 OpenSSL 构建，也可以编译为 WebAssembly（`wasm32`）。

从旧版本升级？请按照[迁移指南](https://thisnick.github.io/agent-wechat/zh-cn/setup/migrate/)操作，并保留你的 Profile 和备份。

## 相关项目

- [LiteTalk（小而美）](https://github.com/teest114514/LiteTalk) 是基于 Agent WeChat 和 `agent-wechat-alpha` 构建的独立 SwiftUI iPhone 客户端，支持直连微信，无需桌面服务或 Hub 常驻。
- [whochats](https://github.com/bbkingisking/whochats) 是基于 Agent WeChat 后端构建的独立轻量桌面客户端，使用 Rust 和 GPUI 编写。

## 体验与贡献

无需连接微信，即可使用模拟账号和媒体体验客户端：

```bash
pnpm install --frozen-lockfile
pnpm client:dev
```

前置条件与场景控制，请参阅[客户端预览指南](packages/client-ui/README.md)和[模拟器指南](packages/native-client-rust/crates/wechat-simulator/README.md)。如需构建并测试改动，请先阅读 [AGENTS.md](AGENTS.md) 和[构建指南](https://thisnick.github.io/agent-wechat/zh-cn/reference/build/)。

[演示素材与画廊源码](docs/demo/gallery/README.md)包含成片视频、截图、合成的视觉测试素材和图片生成脚本。[视频剪辑源码](docs/demo/video/README.md)保留了动态标题、时间轴和原创配乐；私有的原始录屏不纳入 Git 仓库。

## 许可证

Agent WeChat 的原创项目代码采用 [MIT 许可证](LICENSE)。第三方组件保留其原有的许可证和声明；请查阅[随附声明](packages/cli/THIRD_PARTY_NOTICES.txt)、各组件的独立声明，以及 [Inter 字体许可证](docs/demo/video/fonts/OFL.txt)。
