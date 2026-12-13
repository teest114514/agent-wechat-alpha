# Agent WeChat

[English](README.md) | 简体中文

## 📌 近期架构变更与影响范围（按时间倒序）

> 每次功能、架构或上游同步变动均按日期时间倒序置顶记录，方便快速掌握对 **macOS 桌面端（Tauri）**、**前端 UI**、**本地原生 Rust 后端（`wx`）** 等各层的影响范围与构建要求。

### 2026-12-14 03:16 — 同步上游 v4.6.0–v4.7.1（`4b6e78eb`）（`b60414c5`）

- **上游同步范围（`711c8aa4` `v4.5.0` → `upstream/main` `4b6e78eb`，涵盖 `v4.6.0`–`v4.7.1` 与 `#1246`）**：
  - **普通微信红包支持（`#1241`、`#1243`、`#1244`）**：贯通协议层、HTTP API（`red_packets.rs` / `RedPacketQuery` / `RedPacketView` / `RedPacketOpenResult`）、`wx` CLI 与前端 `RedPacketCard` / `RedPacketDialog`，支持普通红包的封面状态检查、拆开与详情回溯。
  - **环回 HTTP 流式媒体代理与视频优化（`#1225`、`#1232`）**：桌面端新增 `media_stream.rs` 本地环回 HTTP/1.1 代理（`http://127.0.0.1:<port>/<token>/v1/...`）替代旧的 `wxmedia:` 自定义协议，并接入 Channels singleflight/ticket 缓存、O(1) 内存视频文件落盘下载及分段 Range 流水线；`tauri.conf.json` CSP 升级放行 `http://127.0.0.1:*`。
  - **长截图限额提升与体验修复**：允许最高 `32,768 px` 单边纵长截图编解码与发送（`#1226`、`#1227`、`#1229`）；图片加载/待发条挂载时保持滚动至最新消息（`#1234`）；1:1 私聊顶栏按钮右对齐（`#1236`）；刷新主 README 演示与 `--allow-scripts` CLI 安装指引（`#1239`、`#1240`）；修复 Windows 模拟器登录轮询超时（`#1246`）；对齐版本至 `4.7.1`（`client-ui` `0.15.1`）。
- **Alpha 独有功能保留与融合优化**：
  - **扩展与实时能力完整保留**：保留 WCDB 实时同步/差异视图与跳转定位（`wcdb`、`revealExternal`）、`wechat-hub`、`/mcp` 服务端点、`chatlog` 扩展库/摘要/关键字推送/撤回快照、`ChatlogExtensionsClient`、`ControlState` 保护，以及 `media_download.rs` 表情贴纸备选解码。
  - **桌面端与 UI 融合**：`preview_http.rs` 与新 `media_stream.rs` 协同运行，并清理 `tauri.macos.conf.json` 中已过时的 `wxmedia:` CSP 覆盖；`connection.ts` 与 `desktop.ts` 并行保留 `openMediaPreview`/`desktopLocal` 与 `desktopMediaStreamBaseUrl`/`desktopMediaStreamUrl`/`tryDesktopMediaStreamUrl`；`media.tsx` 将 Alpha `buffered` 流式兜底融入上游原子状态版 `useAssetPreview`，同时保留 `fallbackStickerNode`；`conversation-messages.tsx` 融合 `<alpha.Timeline>`、`wcdb.isEmpty` 与上游 `pendingSends` / `PendingAttachments`；保留通讯录/群设置扩展、截图、性能监视器及 [alpha-installers.yml](.github/workflows/alpha-installers.yml)；重新生成 `native.generated.ts` 与 HTTP 接口清单并更新 `code-size.baseline.json`。
  - **保持自动更新器禁用**：继续移除 `updates.rs`、`tauri-plugin-updater`、`plugins.updater` 与 `<DesktopUpdates />`，保持 `config.rs` 中 `automatic_updates: false`。
- **Linux x86_64 全量验证**：
  - **Native Rust（16 crates）**：`3,210 passed, 0 failed, 1 ignored`（`history_latency_benchmark`）+ `2` doc-tests（`wechat_protocol` + `wechat_hub`）；`cargo fmt --check` 与 `cargo clippy --all-targets -- -D warnings` 均为 `0 warnings`。
  - **Desktop Tauri（`packages/desktop/src-tauri`）**：`110 passed, 0 failed, 4 ignored`；`cargo fmt --check` 与 `cargo clippy --all-targets -- -D warnings` 均为 `0 warnings`。
  - **JS / TS / UI / i18n / CI**：`shared` & `client-ui` 构建（`2,365` 模块）、`pnpm typecheck`（`7/7`）、`pnpm i18n check`、`i18n`（`27/27`）、`shared`（`100/100`）、`client-ui`（`775/775`）、`desktop`+`cli`（`69/69`）、`scripts/ci`（`98/98`）、`cache-key.test.py`（`19/19`，`1 skipped`）、`@agent-wechat/agent-wechat`（`530 passed, 1 skipped`）、`pnpm interfaces --check`、`pnpm code-size`（`1,579` 文件）及 `pnpm lint` 全部通过。（`packages/desktop/test/wechat-key-capture.test.py` 保持未改动，依赖 macOS `libcommonCrypto.dylib`。）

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

**面向桌面端、AI 智能体与自动化的开源微信替代客户端。**

以原生桌面应用、命令行（CLI）、HTTP API 或 AI 智能体的方式使用微信，无需运行官方微信客户端。基于官方 Linux 版微信实现，Agent WeChat 致力于将完整的微信客户端能力带到桌面端、CLI、API 与你的 AI 智能体。

[快速上手](#快速上手) · [为什么选择 Agent WeChat](#为什么选择-agent-wechat) · [功能支持](#功能支持) · [OpenClaw](#openclaw) · [文档](https://thisnick.github.io/agent-wechat/zh-cn/) · [Alpha 下载](https://github.com/teest114514/agent-wechat-alpha/releases) · [上游下载](https://github.com/thisnick/agent-wechat/releases)

## 效果演示

https://github.com/user-attachments/assets/62a60a63-18c3-40c0-a450-31c80e4d6070

官方微信客户端与 Agent WeChat 实时对话演示。

![Agent WeChat 桌面端展示引用回复与图片收发；其他会话已模糊处理](docs/public/demo/desktop.jpg)

## 为什么选择 Agent WeChat

- **无需官方客户端，无 RPA。** 使用 Rust 直接与微信通信——不依赖界面模拟点击、无障碍抓取、VNC 容器，也不做易随版本更新失效的 Windows DLL/内存注入。
- **完整的微信账号 API 与 CLI 能力。** 端到端覆盖日常微信功能：私聊、群聊、原图与原视频、语音消息、微信视频号、表情、语音与视频通话、朋友圈、收藏、转账与好友隐私设置。
- **面向自动化的功能对等。** 桌面应用、`wx` CLI、HTTP/WebSocket API 与 OpenClaw 插件共享同一套后端，并为脚本和智能体提供更精细的控制能力（JSON CLI、事件流、限定范围 API 令牌、无头媒体通话、离线 Profile 读取）。
- **兼容官方 Linux Profile。** 可在官方应用关闭时直接读写受支持的 Linux 版微信 Profile，也可完全独立运行。
- **可嵌入 Rust、WebAssembly 与 Node.js。** 需要底层完全控制权？纯 Rust 实现、兼容 `wasm32` 的 `wechat-protocol` 库无需运行 Daemon，即可直接用于 Node.js/WebAssembly 或你自己的原生应用。

## 快速上手

### 桌面应用

1. 从 [Alpha Releases](https://github.com/teest114514/agent-wechat-alpha/releases) 下载对应平台的安装包（或查看[上游发布](https://github.com/thisnick/agent-wechat/releases)；内置界面、`wx` CLI 与 FFmpeg）。
2. 选择 **使用此设备** 运行本地 Hub，或选择 **连接到其他 Hub**。
3. 添加微信 Profile 并在手机上确认登录。

详见[桌面端指南](https://thisnick.github.io/agent-wechat/zh-cn/start/desktop/)与[平台验收状态](RELEASING.md#platform-release-candidate-acceptance)。

### CLI 与 HTTP API

```bash
npm install -g --allow-scripts=@agent-wechat/cli @agent-wechat/cli
wx serve
```

在第二个终端中登录（如需接管已备份且已关闭的 Linux 版微信官方 Profile，请加上 `--official`）：

```bash
wx auth login
wx chats list
wx messages send CHAT_ID --text "Hello from wx"
wx moments list --limit 10
wx favorites list --limit 10
wx events --watch
```

详见[其他安装方式](https://thisnick.github.io/agent-wechat/zh-cn/start/install/)（pnpm、独立二进制、Docker）、[CLI 用法](https://thisnick.github.io/agent-wechat/zh-cn/use/read/)、[HTTP API](https://thisnick.github.io/agent-wechat/zh-cn/api/overview/) 与[服务端部署](https://thisnick.github.io/agent-wechat/zh-cn/start/run/)。如需语音和视频处理，请在 Daemon 主机安装 FFmpeg。

### OpenClaw

安装官方插件，将 AI 智能体接入微信：

```bash
openclaw plugins install @agent-wechat/agent-wechat
```

按照 [OpenClaw 安装指南](https://thisnick.github.io/agent-wechat/zh-cn/start/openclaw/)选择账号并配置私聊/群聊白名单（默认禁用）。智能体可直接使用多模态文本、视觉图片、语音转写与原生语音回复、视频/文件附件、表情、语音通话、`@` 提醒门控，以及 19 个结构化工具（`wechat_history`、`wechat_search`、`wechat_media`、`wechat_forward`、`wechat_contacts`、`wechat_stickers`、`wechat_call`、可选的 `wechat_archive_*` 等）。详见[智能体工具](https://thisnick.github.io/agent-wechat/zh-cn/openclaw/tools/)与[访问策略](https://thisnick.github.io/agent-wechat/zh-cn/openclaw/access/)。

## 功能支持

| 领域 | 支持能力 |
| --- | --- |
| **消息与富媒体内容** | 私聊与群聊；文本、引用回复、`@` 提醒、链接/音乐卡片、名片、位置、接龙、拍一拍、撤回、公众号文章转 Markdown、企业微信媒体，以及逐条/合并转发（1–100 条消息或聊天记录）。 |
| **媒体与视频号** | 压缩或原画质图片（支持超长截图）与视频；文件；原生 SILK 语音消息（支持播放超 60 秒语音）；聊天/朋友圈/收藏内联 HTTP Range 流式播放视频与视频号；自动下载缓存。 |
| **语音与视频通话** | 在桌面应用（预览、画中画、分屏聊天）与 `wx calls` 中拨打和接听一对一及群语音/视频通话；通过 `wx calls session` 与通话 WebSocket 运行无头合成/文件通话；OpenClaw 语音通话。 |
| **朋友圈与收藏** | 浏览时间线与相册、带可见范围发布动态、点赞/评论/回复及下载媒体；创建和编辑富文本收藏笔记（支持最大 200 MiB 附件）、管理标签与导出媒体。 |
| **联系人、群聊与表情** | 好友申请、备注、标签、星标/黑名单、单聊朋友圈权限；建群/成员/群设置管理；置顶、消息免打扰与折叠的群聊；动态自定义表情与免费官方表情包。 |
| **转账与红包** | 原位追踪转账与红包状态更新；收款或退回待处理转账，查看或拆开普通红包。 |
| **官方 Linux Profile** | 在官方客户端关闭时直接读写受支持的 Linux 版微信 Profile（同一时间单一写入者），以及无需 Daemon 或联网的 `wx profiles` 离线读取。 |

搜索范围覆盖本地已存储历史；不支持付费表情包；OpenClaw 通话仅支持语音。各功能的详细边界与限制请查阅[完整文档](https://thisnick.github.io/agent-wechat/zh-cn/)。

## 架构与库

```mermaid
flowchart LR
  Desktop[桌面与 Web 应用] --> API[HTTP、SSE 与通话 WS]
  CLI[wx CLI] --> API
  Agents[OpenClaw 与自定义脚本] --> API
  subgraph Host[你的设备或服务器]
    API --> Daemon[Rust Daemon / wechat-hub]
    Daemon --> Profile[(微信 Profile)]
    Daemon --> Store[(凭据、任务与事件)]
  end
  Custom[Rust / Node.js WASM 应用] --> Crates[wechat-protocol 等已发布库]
  Daemon --> Crates
  Crates <--> WeChat[微信服务器]
```

希望跳过 Daemon 直接基于协议开发？可使用发布在 [crates.io](https://crates.io/crates/wechat-protocol) 上的底层库：

- **`wechat-protocol`** —— 异步、纯 Rust 实现（无 OpenSSL 依赖），支持编译到 **`wasm32-unknown-unknown`** 并提供可插拔传输层，可直接在 **Node.js / WebAssembly** 或原生应用中运行。
- **`wechat-profile`、`wechat-calls`、`wechat-media`、`wechat-platform`** —— 官方 Linux Profile 读写、通话会话/Opus/PCM 与媒体/表情处理库。
- **`wechat-hub`** —— 将完整的 `wx serve` 后端直接嵌入你自己的 Rust 可执行文件。

详见[架构指南](https://thisnick.github.io/agent-wechat/zh-cn/how-it-works/architecture/)与[使用 Rust 库](https://thisnick.github.io/agent-wechat/zh-cn/api/rust/)。

## 基于 Agent WeChat 构建

- [LiteTalk（小而美）](https://github.com/teest114514/LiteTalk) —— SwiftUI iPhone 客户端，直连微信，无需常驻 Hub。
- [whochats](https://github.com/bbkingisking/whochats) —— 基于 Agent WeChat 后端的 Rust/GPUI 轻量桌面客户端。

## 无需账号即可体验

使用内置模拟器的合成会话与媒体在本地预览客户端界面：

```bash
pnpm install --frozen-lockfile
pnpm client:dev
```

正在使用 Agent WeChat？欢迎在[讨论区分享你的项目](https://github.com/thisnick/agent-wechat/discussions/954)，或参与[用途投票](https://github.com/thisnick/agent-wechat/discussions/955)与[部署方式投票](https://github.com/thisnick/agent-wechat/discussions/956)（本软件不收集任何遥测数据）。参与贡献请查阅 [AGENTS.md](AGENTS.md) 与[源码构建指南](https://thisnick.github.io/agent-wechat/zh-cn/contribute/build/)；演示脚本位于 [docs/demo/video](docs/demo/video/README.md) 与 [docs/demo/gallery](docs/demo/gallery/README.md)。

## 贡献者

<a href="https://github.com/thisnick/agent-wechat/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=thisnick/agent-wechat" alt="贡献者" />
</a>

## 许可证

MIT 许可证（[LICENSE](LICENSE)）。第三方组件声明见 [THIRD_PARTY_NOTICES.txt](packages/cli/THIRD_PARTY_NOTICES.txt) 与 [OFL.txt](docs/demo/video/fonts/OFL.txt)。
