# 局域网播放设计

## 目标

在 HHub 桌面端开启「局域网播放」后，同一局域网内的手机、平板或电脑可以直接用浏览器打开一个地址，浏览全部视频、筛选并流式播放；播放计入桌面端的播放次数与播放月历。

## 范围

- 桌面端内嵌 HTTP 服务，随开关启动/停止，随应用退出而关闭。
- 浏览器端提供只读的库浏览、搜索、收藏/标签筛选、排序与播放。
- 侧边栏提供快捷开关；设置页提供完整控制（端口、状态、地址）。
- 不做鉴权、HTTPS、公网访问、转码、字幕、缩略图与跨设备进度同步。

## 架构

```
Vue App (设置页 / 侧边栏)
   │ invoke start_lan_server / stop_lan_server / get_lan_status
   ▼
Tauri AppState ──> LanServer (axum, 0.0.0.0:port)
                       │
                       ├─ GET /                      内嵌播放页
                       ├─ GET /lan.css, /lan.js
                       ├─ GET /api/library           列表 + 标签
                       ├─ GET /api/videos/{id}/stream  Range 流式播放
                       ├─ POST /api/videos/{id}/play  记录播放
                       └─ GET /api/health
                       │
                       ▼
                  MediaLibrary (同一个 app.db / videos 目录)
```

### 组件边界

| 单元 | 职责 | 依赖 |
| --- | --- | --- |
| `lan_server.rs` | 服务生命周期、HTTP 路由、Range 解析与流式输出、局域网地址探测 | `MediaLibrary`、axum、tokio |
| `MediaLibrary` | 现有媒体库逻辑；新增 `lan_port` 读写与旧库迁移 | rusqlite |
| `src-tauri/lan/*` | 独立静态播放页，无框架、无 CDN | 浏览器原生 API |
| `src/lib/lan.ts` | 桌面端纯函数：地址格式化、端口校验 | 无 |
| `App.vue` | 侧边栏快捷入口与设置页控制 | `src/lib/api.ts` |

服务不复制媒体库业务逻辑，列表、播放记录与文件路径都通过 `MediaLibrary` 获取。流式接口只按视频 id 查询，不接受任意路径，避免目录穿越。

## 数据与接口

`GET /api/library`：

```json
{
  "videos": [
    {
      "id": "uuid",
      "title": "标题",
      "mimeType": "video/mp4",
      "fileSize": 123,
      "isFavorite": false,
      "tagIds": ["uuid"],
      "playCount": 3,
      "createdAt": 1765000000
    }
  ],
  "tags": [{ "id": "uuid", "name": "标签", "createdAt": 0 }]
}
```

- 不返回 `storedPath`、`fileName` 等磁盘信息。
- 列表一次返回全量，浏览器端完成搜索、筛选、排序，交互即时。

`GET /api/videos/{id}/stream`：

- 支持单个 `Range`，返回 `206` 与 `Content-Range`；合法请求可拖进度条。
- 越界返回 `416` 与 `Content-Range: bytes */size`。
- 多段 `Range` 忽略范围，返回完整 `200`（浏览器可正常播放）。
- 未知 id 或文件丢失返回 `404` JSON。
- 响应头包含 `Accept-Ranges: bytes`、正确的 `Content-Type` 与 `Content-Length`，响应体为异步文件流，不整文件读入内存。

`POST /api/videos/{id}/play`：写入当天 `video_play_stats` 并返回 `{ "playCount": n }`。

## 生命周期

- 开关状态不持久化：每次启动应用默认关闭。
- 端口持久化在 `app_settings.lan_port`，默认 `7788`，允许 `1024–65535`；运行中不允许修改。
- 启动时先校验端口，再绑定 `0.0.0.0`，绑定成功后才持久化端口并进入运行状态；绑定失败返回可读错误，开关保持关闭。
- 停止时发送关闭信号并终止服务任务；应用退出时任务随进程结束，端口释放。
- `get_lan_status` 检查后台任务是否已结束，若异常退出则自动回到「已关闭」，避免界面状态与真实服务不一致。

## 局域网地址

用 UDP socket 连接探测默认路由的本机 IPv4（不发送数据包），失败时回退 `127.0.0.1` 并给出提示。地址形如 `http://192.168.1.5:7788`，桌面端只负责展示和复制。

## 桌面端交互

- 侧边栏底部、资源库/设置上方新增「局域网播放」按钮：关闭时灰色 `WifiOff`，开启后强调色 `Wifi`；展开时在按钮下方显示地址与复制按钮，收起时地址写入 `title`/`aria-label`。
- 点击快捷入口：关闭状态用已保存端口启动（按钮加载态，失败就地显示红字），开启状态立即停止。
- 设置页新增「局域网播放」面板：状态、地址、复制、在浏览器打开、端口输入与启动/停止按钮、错误信息。
- 两处共用同一份 `lanStatus` 状态，启动时初始化。

## 播放页

- 顶部品牌、视频数量与搜索框；筛选 chips：全部、收藏、各标签；排序：添加时间/标题/播放次数。
- 视频卡片展示标题、大小、标签、播放次数；空状态与加载状态明确。
- 点击进入播放器视图：原生 `<video controls autoplay>`、上一条/下一条、自动连播开关、返回列表；当前播放队列为当时的筛选结果。
- 首次播放触发一次 `POST /play`；`video` 报错时提示浏览器可能不支持该编码。
- 深色/浅色跟随 `prefers-color-scheme`，移动端单列、桌面端多列；不加载任何外部资源。

## 错误处理

| 场景 | 行为 |
| --- | --- |
| 端口被占用/无权限 | 启动失败，开关回滚，界面显示可读错误与换端口建议 |
| 端口小于 1024 | 直接拒绝并提示 |
| 无局域网地址 | 回退 `127.0.0.1`，提示仅本机可访问 |
| 视频文件被外部删除 | 播放页显示「文件已丢失」 |
| 浏览器不支持编码 | 播放器显示提示，不无限加载 |
| 服务任务异常结束 | 状态查询自动纠正为关闭 |

## 测试

- Rust 单元：`parse_range_header` 的完整、开放区间、后缀、越界、畸形、多段；端口校验；旧库迁移（无 `lan_port` 列时补列、默认值正确、密码锁配置不丢）。
- Rust 接口测试：临时媒体库 + `Router::oneshot`：列表字段且不含磁盘路径；`Range: bytes=2-5` 返回 `206` 与正确内容；未知 id `404`；播放后计数增加。
- 前端 Vitest：`formatLanUrl`、`normalizeLanPort`。
- 收尾：`pnpm build`、`pnpm exec vitest run`、`cargo test --manifest-path src-tauri/Cargo.toml`。

## 已知限制

- 能否播放取决于浏览器对该编码/容器的支持；HEVC 等格式在部分浏览器不可播。
- 无鉴权，局域网内拿到地址即可访问，这符合当前产品选择。
- 服务只监听 IPv4，不处理 IPv6-only 网络。
