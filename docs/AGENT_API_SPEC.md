# Agent HID API Specification v1.0

跨平台统一的 AI Agent 输入控制 API 规范。

## 概述

本规范定义了 AI Agent 控制设备输入的 JSON API 格式，适用于：
- **Desktop**: useHID (macOS/Linux/Windows)
- **Android**: flutter_automate
- **iOS**: 暂不支持

## 通用格式

### 请求

```json
{
  "action": "action_name",
  "param1": "value1",
  "param2": "value2"
}
```

### 响应

```json
// 成功；error 字段始终存在且为 null
{
  "success": true,
  "error": null
  // 其他返回字段...
}

// 失败；message 是供诊断使用的描述，不作为程序分支依据
{
  "success": false,
  "error": "invalid_params",
  "message": "Unknown field 'extra' for action 'click'"
}
```

稳定错误码：`invalid_json`、`invalid_params`、`unsupported_action`、`unsupported_platform`、`unsupported_character`、`permission_denied`、`target_not_found`、`target_stale`、`cancelled`、`busy`、`verification_failed`、`failsafe_triggered`、`backend_error`、`timeout`。语法错误使用 `invalid_json`；字段缺失、类型/范围错误、未知字段和非法枚举值使用 `invalid_params`；只有确定性等待条件在 deadline 前未出现时使用 `timeout`。

所有实现都必须严格校验请求，未知字段不能被忽略。`x`/`y` 坐标若提供必须成对出现，坐标使用 Desktop 逻辑屏幕坐标。

### 执行模型与兼容名

`AgentHID`、CLI 和 Python 入口为**同步阻塞**调用；每次调用返回后操作已完成或已失败。动画、输入间隔和长按都会阻塞执行线程。Rust 另提供下文的 `AgentSession`，以进程内 job、事件和有界等待调度同一个 JSON 协议；这不是持久任务队列，也不表示 CLI、Go、Python 或 Node 已增加异步绑定。

Desktop 的规范短名为 `move`、`move_to`、`click`、`double_click`、`scroll`、`drag`、`drag_to`。Agent v1 生命周期内保留对应旧名 `mouse_move`、`mouse_move_to`、`mouse_click`、`mouse_double_click`、`mouse_scroll`、`mouse_drag`、`mouse_drag_to`。`mouse_down`、`mouse_up`、`key_down`、`key_up` 等没有额外短名。

### validate - 无副作用静态校验

唯一请求形式为：

```json
{"action": "validate", "request": {"action": "click", "x": 100, "y": 200}}
```

有效嵌套请求返回 `{"success":true,"error":null,"valid:true}`。无效请求返回 `success:false`、`valid:false` 以及正常执行会得到的同一稳定错误码和诊断消息。拒绝嵌套 `validate`，不提供全局 `dry_run`。

`validate` 与正常执行共用严格 JSON 解析、兼容名归一化、静态语义检查和模板/mask PNG 准备，但不会执行动作。它不会创建输入设备、查询屏幕或光标、截图、枚举窗口/AX、修改 failsafe 状态或 sleep。因此可以用它预检输入、窗口、截图、匹配和等待请求；有效结果不表示运行时权限、目标窗口或图像当前可用。

---

## State + Action 引擎

`capabilities`、`preflight`、`observe`、`act` 和 `cancel` 是 Desktop 的引擎控制动作。它们沿用同一个同步 `execute_json` 入口和严格 JSON 规则；`preflight.request` 与 `act.request` 只能包含旧可执行动作，不能嵌套 `validate`、`capabilities`、`preflight`、`observe`、`act` 或 `cancel`。这些新动作的 schema 可以放入 `validate.request` 做纯静态校验。

### capabilities - 运行期能力与权限

```json
{"action": "capabilities"}
```

```json
{
  "success": true,
  "error": null,
  "capabilities": {
    "agent_contract_version": 1,
    "state_schema_version": 1,
    "platform": "macos",
    "features": {
      "mouse": {
        "supported": true,
        "status": "available",
        "backend": "iohid_user_device",
        "permission": "granted"
      }
    }
  }
}
```

`features` 包含 `mouse`、`keyboard`、`gamepad`、`displays`、`cursor`、`window_read`、`window_write`、`accessibility`、`element_target` 和 `capture`。`supported` 表示编译/平台支持，`status` 为 `available|unavailable|unknown`，`permission` 为 `granted|denied|not_required|unknown|not_applicable`；可选 `backend` 和 `detail` 提供诊断。单项不可用不会使整个 `capabilities` 调用失败。`element_target` 是 scoped semantic resolver 的独立能力：macOS 使用 ApplicationServices AX，Windows 使用 UIA RawView，Linux 首版明确为 `supported:false`（未实现 AT-SPI），不能因为旧 xdotool UI tree 可用就宣称支持。

CGWindow 可读不代表 AX 可写，gamepad 也不从 mouse/keyboard 推断。macOS 使用不弹窗的 AX trust 和 screen-recording 检查；HID 探测只创建并销毁零状态后端，不发送 input report。后端名包括 `iohid_user_device` 和 `cgevent`。没有可信探测时返回 `unknown`，不能将权限未知写成已授权。

### preflight - 静态校验后的运行期预检

```json
{"action": "preflight", "request": {"action": "window_move", "id": "42", "x": 100, "y": 120}}
```

```json
{
  "success": true,
  "error": null,
  "preflight": {
    "ready": true,
    "checks": [
      {"check": "schema", "status": "passed"},
      {"check": "capability.window_write", "status": "passed"},
      {"check": "target.window", "status": "passed"}
    ]
  }
}
```

checks 按 schema、capabilities、target 的顺序返回，状态为 `passed|failed|unknown|not_run`。静态校验失败时只返回 schema check，不查询权限、设备、显示器或窗口。运行期预检不发送输入、不修改窗口，也不为图像请求实际 capture/match 或为 targeted input 解析元素；`wait_for_window` 不要求目标在预检时已经存在。`ready:false` 表示存在确定失败；`unknown` 是 advisory，目前不阻止后续 `act` 尝试。预检与执行之间桌面仍可能变化。

### observe - 有作用域的状态快照

```json
{
  "action": "observe",
  "scope": {
    "displays": true,
    "windows": true,
    "cursor": true,
    "accessibility": {"depth": 3, "max_elements": 256, "app": "Python"},
    "capture": {"region": {"x": 100, "y": 100, "width": 640, "height": 480}, "max_bytes": 8388608}
  }
}
```

默认只读取 displays、windows 和 cursor；AX 与 capture 必须 opt-in。capture 必须且只能选择当前 `display` ID 或全局逻辑 `region`，不提供默认全屏。AX depth 为 1–8、默认 3，`max_elements` 为 1–1000、默认 256，返回 `tree` 和真实节点被省略时的 `truncated:true`。capture 默认最多 8 MiB，允许上限 16 MiB；超限返回组件错误，不返回图像，也不静默缩放。

```json
{
  "success": true,
  "error": null,
  "snapshot": {
    "schema_version": 1,
    "state_version": 7,
    "timestamp_ms": 1250,
    "requested_scope": {"displays": true, "windows": true, "cursor": true},
    "effective_scope": {"displays": true, "windows": true, "cursor": true, "accessibility": false, "capture": false},
    "displays": [],
    "windows": [],
    "cursor": {"x": 100, "y": 200},
    "errors": []
  }
}
```

查询顺序固定为 displays → windows → cursor → accessibility → capture。各组件独立读取，**不是同一时刻的原子桌面快照**。失败组件的字段省略并增加 `errors`，不能伪造成空数组或空树；部分成功时 `success:true`，全部失败时 `success:false` 且仍返回 snapshot。`capture` 包含 `metadata` 与 Base64 PNG `data`。

`timestamp_ms` 从 AgentHID 创建时的单调时钟起算，不是 Unix 时间。`state_version` 是每个 AgentHID 实例的 checked u64 revision，不是全局桌面版本，也不证明其他进程没有改动桌面。每次完成 observe 增加一次；旧 mutation 和通过前置条件的 act mutation 也增加。静态校验、busy、权限、precondition 或 targeted action resolution 失败不增加。

### act - 前置条件、提交回执和验证

```json
{
  "action": "act",
  "action_id": "fixture-move-7f3c",
  "request": {"action": "window_move", "id": "42", "x": 160, "y": 140},
  "preconditions": {
    "state_version": 7,
    "window": {"id": "42", "title": "useHID Fixture", "app": "Python", "bounds": {"x": 100, "y": 100, "width": 500, "height": 340}}
  },
  "verify": {
    "window": {"id": "42", "exists": true, "bounds": {"x": 160, "y": 140, "width": 500, "height": 340}},
    "timeout_ms": 1000,
    "poll_interval_ms": 50
  }
}
```

`action_id` 为 1–128 个 ASCII 字母、数字、`.`、`_`、`:`、`-`，只用于关联和取消，**不是幂等键**；活动 ID 不能重复。window precondition 必须搭配 window request 并包含当前 native `id`，title/app/bounds 可选且精确比较。目标不存在返回 `target_not_found`，revision、属性或请求/precondition 目标不一致返回 `target_stale`。act 在执行前把窗口 selector 固定为当前 native ID；native ID 可能被操作系统复用，检查与系统调用之间仍有不可避免的小竞态。

```json
{
  "success": true,
  "error": null,
  "receipt": {
    "action_id": "fixture-move-7f3c",
    "state_version": 8,
    "validated": true,
    "submission": {"status": "submitted"},
    "verification": {"status": "passed"},
    "cleanup": {"status": "not_needed"}
  }
}
```

静态失败的 act 尽可能返回 `validated:false` 的 receipt。`submission.status` 为：

- `not_attempted`：尚未开始提交；
- `emitted`：HID report 或绝对鼠标移动已被后端接受；
- `submitted`：窗口等系统 mutation 已提交成功；
- `partial`：已有成功提交后发生失败；
- `unknown`：第一次底层调用失败，无法确认是否提交；
- `not_applicable`：只读 act。

**`emitted/submitted` 不表示目标应用已经处理输入。** `verify` 提供两种互斥形式：原有 `window` 验证和新的 `condition` 验证。`window` 验证检查窗口 presence 和 id/title/app/bounds；`condition` 使用下文的有界 Condition。两者默认 timeout 1000 ms、poll 50 ms，零 timeout 只探测一次。旧窗口验证的 `exists:false` 不能同时提供 title/app/bounds。验证 deadline 到达仍未匹配返回 `verification_failed`，但保留 submission receipt。条件探测的权限或后端错误立即返回其稳定错误码，不伪装成 verification timeout；旧窗口验证继续把查询失败归为 `verification_failed`，保持兼容。

`verification.status` 为 `not_requested|passed|failed`，`cleanup.status` 为 `not_needed|passed|failed`。执行开始后的取消、错误、failsafe 或验证失败会 best-effort neutralize，绕过取消/failsafe 并重试一轮；cleanup 失败追加诊断，但不替换原始错误。执行前被拒绝的请求不 neutralize，也不增加 revision。成功的显式 `key_down`/`mouse_down` 保持按住，AgentHID Drop 时释放已创建设备。

### cancel、并发与同步绑定边界

```json
{"action": "cancel", "action_id": "fixture-move-7f3c"}
```

```json
{"success": true, "error": null, "cancel": {"action_id": "fixture-move-7f3c", "status": "signalled"}}
```

`cancel.status` 为 `signalled|already_signalled|not_active`。取消仅对当前进程内活动 act 生效，是协作式 checkpoint 语义：不杀线程，不强制中断 OS 调用，不 retroactively 修改已完成 receipt，未注册 ID 也不会保留给未来动作。独立 CLI 进程之间不能互相取消。

所有 legacy 和 act mutation 共用进程内 nonblocking gate；第二个 mutation 返回 `busy`，read-only 和 cancel 不等待 gate。不同进程不共享 gate 或 registry。Rust 同实例仍受 `&mut` 限制；Python core 执行期间释放 GIL，可由另一线程/句柄取消；Go 可由另一 goroutine 取消；C ABI v1 在同一句柄 mutex 内为严格 cancel 请求提供锁前 fast path，导出符号和 opaque layout 不变。Node `executeJson` 仍同步阻塞 event loop，取消需要 worker thread/第二句柄。Rust `AgentSession` 不改变这些既有 wire 和绑定契约。

### Rust AgentSession - 有界任务、事件与安全关闭

`usehid::AgentSession` 在创建时启动专用线程，并在该线程创建、使用及 drop 唯一 `AgentHID`。请求仍使用 `execute_json` 的原始 JSON 字符串；不新增 wire action，也不改变 `fixtures/agent/v1/contract.json`。`submit` 只负责调度，不提前校验 schema，不表示 input 已提交；排队中、运行中和最终状态由 session 自己的 `JobStatus` 表示，不与 HID `submission.status` 混用。

```rust
use std::time::Duration;
use usehid::{AgentSession, EventCursor, JobStatus};

let session = AgentSession::new();
let id = session.submit(r#"{"action":"capabilities"}"#)?;
assert_eq!(session.wait_for(id, Some(Duration::from_secs(5)))?.status,
           JobStatus::Succeeded);
let result = session.result(id)?;
assert_eq!(result.success, true);

// Replays accepted/started/terminal; use each event's sequence as next cursor.
let events = session.next_event(EventCursor(0), Some(Duration::ZERO))?;
session.close()?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

控制接口：

| 接口 | 语义 |
| --- | --- |
| `submit(json)` | FIFO 入队并返回 `JobId(u64)`；closed、queue full 或 worker failed 明确报错。 |
| `job_status(id)` | `queued/running/succeeded/failed/cancelled`；已移除或超过 TTL 返回 expired。 |
| `wait_for(id, timeout)` | 等待最终状态；调用者超时返回当前 queued/running，**不取消任务**。 |
| `result(id)` | 返回尚保留的原始 `AgentResult`，包括 submission/verification/cleanup receipt。pending 返回 `job_pending`，queued-cancelled 返回 `no_result`，被回收或 TTL 到期返回 `expired`。 |
| `next_event(cursor, timeout)` | 返回 sequence 严格大于 cursor 的当前有界列表；没有事件时等待到 timeout，不阻塞执行线程。 |
| `cancel_job(id)` | queued 由调度器原子取消；running 仅把带非空 `action_id` 的 act 委托给 core `cancel_action`，其他返回 `not_cancellable`。 |
| `close()` | 拒绝新 submit、取消 queued、等待 running execution/cleanup 完成、drop `AgentHID` 并 join worker。可并发、可重复；不 detach 桌面 mutation worker。 |

每个 job 依次产生 `accepted`；实际执行时产生 `started`；最后恰好一个 `terminal`。queued-cancelled 可以没有 `started`，其 terminal event 的 `result` 缺省，不伪造核心执行结果。已执行 job 的 terminal event 在结果保存和核心 cleanup 后发布，`SessionEvent.result` 内嵌完整 `AgentResult`，不 flatten 或丢失 receipt。`accepted`、`started`、`terminal` 对应的 job snapshot 保留事件发生时的状态，不会因后续状态变化而改写历史事件。

默认 `SessionConfig` 为：最多 64 个 queued（不含 running）、128 个 terminal job、256 个事件，TTL 60 秒。容量和 TTL 必须非零；`max_retained_jobs/events` 与 `result_ttl` 同时约束结果和历史事件。事件 cursor 0 表示 session 起点；过旧或被逐出 replay window 的 cursor 返回 `expired`，未来 cursor 返回 `worker_failed`，不能伪装成空事件流。当前最新合法 cursor 在所有事件过期后仍可使用。先读取可重放的 terminal 事件，再处理 worker failure。

取消 running job 时，`started` 可能早于核心 active action 注册，因此可能暂时得到 `not_cancellable`；不自动重试、不强制中断 OS 调用，也不声称已回滚已发生的输入。即使核心 action 取消成功，原始执行 receipt 仍可为 `cancelled`、`partial` 或其他最终状态。job wait timeout 与 action/job cancel 是不同操作。

每个 session 的 worker 独立串行，但所有 session 仍共用进程级 nonblocking mutation gate，第二个 mutation 可返回 `busy`。worker panic 会把 running/queued 收口为 failed，保留可重放 terminal，再使控制面报告 `worker_failed`；`close` 仍负责 join。当前仅 Rust core 提供此接口；FFI/Go、Python asyncio、Node async 与持久 CLI session 尚未实现。

---

## 屏幕查询

### size - 获取屏幕尺寸

```json
// 请求
{"action": "size"}

// 响应
{"success": true, "error": null, "width": 1920, "height": 1080}
```

### position - 获取当前触点/鼠标位置

```json
// 请求
{"action": "position"}

// 响应 (Desktop)
{"success": true, "error": null, "x": 100, "y": 200}

// 响应 (Android - 返回最后触点位置，可能为 null)
{"success": true, "error": null, "x": null, "y": null}
```

---

## 点击操作

### click - 点击

```json
// 坐标点击 (推荐)
{"action": "click", "x": 100, "y": 200}

// 当前位置点击 (仅 Desktop)
{"action": "click"}

// 带按钮参数 (仅 Desktop)
{"action": "click", "x": 100, "y": 200, "button": "left"}
```

| 参数 | 类型 | 必须 | 说明 |
|------|------|------|------|
| x | number | Desktop: 否, Android: 是 | X 坐标 |
| y | number | Desktop: 否, Android: 是 | Y 坐标 |
| button | string | 否 | left/right/middle (仅 Desktop) |
| target | object | 否 | scoped semantic 元素目标；不能与 x/y 同时提供 (仅 Desktop) |

### Semantic ElementTarget - 新的 click/type 目标

`click` 和 `type` 可接受 `ElementTarget`，它要求 `window_id` 为当前 native window ID，且至少提供一个语义 selector：

```json
{"window_id":"42","role":"button","name":"Run","depth":8,"max_elements":256}
```

canonical `role` 为 `button`、`text_field`、`window`；也可使用平台原始 `native_role`。`name`、`value`、`description` 精确且 case-sensitive 匹配，所有 selector 按 AND 组合。depth 为 1–8，max_elements 为 1–1000。macOS scoped resolver 中，Chrome 匿名、无值、无描述的布局 `AXGroup` 不增加语义 depth，但其 native 节点仍计入 max_elements；有名称或其他语义的节点保持原深度，普通 observe 树不变。

每次 mutation 都重新获取窗口子树和显示器并解析唯一 actionable 元素，**不缓存旧坐标、AX/UIA handle 或树路径**。多个匹配返回 `invalid_params`（消息包含 `target_ambiguous`），截断树无法证明 mutation uniqueness 时也拒绝执行；不存在、disabled、off-display、stale 同样不发送输入、不推进 revision。解析成功只表示在当前 bounds 内得到 action point，不保证无遮挡。

targeted `click` 需要 mouse、element_target、accessibility 和 displays 能力；targeted `type` 还需要 keyboard。targeted type 在同一线程、同一 mutation 中执行：resolve → absolute move → 左键 click focus → text typing。它不是 clear/replace-text，不调用 AX Focus/Invoke。click focus 已发生但 typing 后阶段失败时保留 `partial`（或首次底层调用失败时的 `unknown`）与 cleanup receipt；错误 verifier 不回滚已发生的操作。`validate` 和 `preflight` 不解析实际元素；`preflight` 只检查运行能力和存在性约束。Linux 返回 `unsupported_platform`。

本版不接受 `double_click`、drag、scroll、key-down 的 target，也不提供持久元素 ID。

### double_click - 双击

```json
{"action": "double_click", "x": 100, "y": 200}
```

### long_click - 长按

```json
{"action": "long_click", "x": 100, "y": 200, "duration": 500}
```

| 参数 | 类型 | 默认值 | 说明 |
|------|------|--------|------|
| duration | number | 500 | 按住时长 (ms)，必须为非负整数 |

Desktop 上 `click`/`double_click`/`long_click` 若带坐标，会先移动到该坐标再使用指定按钮操作；不带坐标时在当前位置操作。Android 必须提供坐标，且不接受 `button`。

---

## 移动操作

### move_to - 移动到绝对坐标

```json
{"action": "move_to", "x": 500, "y": 300}

// 带动画
{"action": "move_to", "x": 500, "y": 300, "duration": 1000, "tween": "ease_out"}
```

| 参数 | 类型 | 必须 | 说明 |
|------|------|------|------|
| x | number | 是 | 目标 X |
| y | number | 是 | 目标 Y |
| duration | number | 否 | 动画时长 (ms) |
| tween | string | 否 | 缓动函数 |

### move - 相对移动

```json
{"action": "move", "x": 100, "y": -50}
```

---

## 滑动/拖拽

### swipe - 滑动

```json
{"action": "swipe", "x1": 500, "y1": 800, "x2": 500, "y2": 200, "duration": 300}
```

| 参数 | 类型 | 必须 | 说明 |
|------|------|------|------|
| x1, y1 | number | 是 | 起点 |
| x2, y2 | number | 是 | 终点 |
| duration | number | 否 | 滑动时长 (ms)，Desktop 默认 300 |

Desktop 将 `swipe` 实现为左键按下、从起点移动到终点、释放左键；移动或失败清理路径都会尝试释放按键。

### swipe_up / swipe_down / swipe_left / swipe_right

```json
{"action": "swipe_up"}
{"action": "swipe_down"}
{"action": "swipe_left"}
{"action": "swipe_right"}
```

Desktop 以屏幕中心为轴，在 25% 与 75% 屏幕宽度/高度之间执行对应方向的滑动；Android 的具体起止点由实现端定义。

### drag - 拖拽 (Desktop)

```json
// 相对拖拽
{"action": "drag", "x": 100, "y": 50}

// 绝对拖拽
{"action": "drag_to", "x": 600, "y": 400}
```

---

## 滚动

### scroll - 滚动

```json
// Desktop: 鼠标滚轮
{"action": "scroll", "delta": -3}

// Android: 等同于短滑动
{"action": "scroll", "direction": "down", "amount": 300}
```

| 参数 | 类型 | 平台 | 说明 |
|------|------|------|------|
| delta | number | Desktop | 滚轮增量 (+上/-下) |
| direction | string | Android | up/down/left/right |
| amount | number | Android | 滚动距离 (px) |

---

## 键盘输入

### type - 输入文本

```json
{"action": "type", "text": "Hello World!"}

// 带间隔 (打字机效果)
{"action": "type", "text": "Hello", "interval": 100}
```

| 参数 | 类型 | 必须 | 说明 |
|------|------|------|------|
| text | string | 是 | 输入文本 |
| interval | number | 否 | 每字符间隔 (ms) |
| target | object | 否 | Scoped text_field target；同一 mutation 内先点击聚焦再输入 (仅 Desktop) |

### key_press - 按键

```json
{"action": "key_press", "key": "enter"}
```

**通用按键**: enter, backspace, delete, tab, escape, space, up, down, left, right, home, end

### key_combo - 组合键 (仅 Desktop)

```json
{"action": "key_combo", "modifiers": ["ctrl"], "key": "c"}
{"action": "key_combo", "modifiers": ["cmd", "shift"], "key": "s"}
```

---

## 系统按键 (仅 Android)

### back - 返回键

```json
{"action": "back"}
```

### home - Home 键

```json
{"action": "home"}
```

### recents - 最近任务

```json
{"action": "recents"}
```

---

## UI 查询 (仅 Android)

### dump_ui - 获取界面元素树

```json
// 请求
{"action": "dump_ui"}

// 响应
{
  "success": true,
  "error": null,
  "package": "com.example.app",
  "activity": "MainActivity",
  "elements": [
    {
      "id": "com.example:id/button",
      "class": "android.widget.Button",
      "text": "Click Me",
      "desc": "Submit button",
      "bounds": {"x": 100, "y": 200, "width": 200, "height": 50},
      "clickable": true,
      "children": []
    }
  ]
}
```

### find_and_click - 查找并点击

```json
{"action": "find_and_click", "text": "确定"}
{"action": "find_and_click", "id": "com.example:id/submit"}
{"action": "find_and_click", "desc": "Submit button"}
```

---

## 安全机制

### failsafe_status - 查询状态

```json
// 请求
{"action": "failsafe_status"}

// 响应
{"success": true, "error": null, "enabled": true, "triggered": false}
```

### failsafe_enable / failsafe_disable

```json
{"action": "failsafe_enable"}
{"action": "failsafe_disable"}
```

### failsafe_reset

```json
{"action": "failsafe_reset"}
```

---

## 平台能力对照表

| Action | Desktop | Android | 说明 |
|--------|:-------:|:-------:|------|
| size | ✅ | ✅ | |
| position | ✅ | ⚠️ | Android 返回 null |
| click | ✅ | ✅ | |
| double_click | ✅ | ✅ | |
| long_click | ✅ | ✅ | |
| move_to | ✅ | ❌ | Android 无鼠标 |
| move | ✅ | ❌ | |
| swipe | ✅ | ✅ | Desktop = drag |
| swipe_up/down/left/right | ⚠️ | ✅ | |
| drag | ✅ | ❌ | Android 用 swipe |
| scroll | ✅ | ✅ | 参数不同 |
| type | ✅ | ✅ | |
| key_press | ✅ | ✅ | |
| key_combo | ✅ | ❌ | |
| back | ❌ | ✅ | |
| home | ❌ | ✅ | |
| recents | ❌ | ✅ | |
| dump_ui | ❌ | ✅ | |
| find_and_click | ❌ | ✅ | |
| find_image | ✅ | ❌ | Desktop 多尺度灰度模板匹配 |
| wait_for / wait_for_window / wait_for_image / wait_for_element | ✅ | ❌ | Desktop 同步只读确定性等待 |
| validate | ✅ | ❌ | Desktop 无副作用静态校验 |
| capabilities / preflight | ✅ | ❌ | Desktop 能力、权限与运行期预检 |
| observe | ✅ | ❌ | Desktop 有作用域、非原子状态快照 |
| act / cancel | ✅ | ❌ | Desktop 前置条件、回执、验证与协作取消 |
| display_list | ✅ | ❌ | Desktop 活动显示器枚举 |
| window_list | ✅ | ❌ | Desktop 原生窗口枚举 |
| window_focus/minimize/maximize/move/resize/close | ✅ | ❌ | 会改变桌面状态 |
| failsafe_* | ✅ | ✅ | |

---

## Desktop 扩展动作

以下动作仅属于 useHID Desktop，不属于 Desktop/Android 通用子集：`capabilities`、`preflight`、`observe`、`act`、`cancel`、`display_list`、`screenshot`、`screenshot_region`、`find_image`、`wait_for_*`、`validate`、`window_*`、`get_ui_tree`、`find_ui_element` 和 `gamepad_*`。截图的 `data` 为 Base64 PNG；Accessibility 和窗口操作的可用性取决于操作系统权限和后端支持。

### display_list - 枚举活动显示器

```json
{"action": "display_list"}
```

```json
{
  "success": true,
  "error": null,
  "displays": [
    {"id": "1234", "bounds": {"x": 0, "y": 0, "width": 1920, "height": 1080}, "primary": true},
    {"id": "5678", "bounds": {"x": -2560, "y": -200, "width": 2560, "height": 1440}, "primary": false}
  ]
}
```

`id` 是当前显示拓扑下的不透明原生字符串，不是数组下标，也不保证跨拓扑变化或跨平台稳定。`bounds` 使用全局逻辑桌面坐标，允许负 origin。macOS 使用十进制 `CGDirectDisplayID`，Windows 使用 monitor device name，Linux X11 使用 XRandR output name；无可用 RANDR 信息时回退为 `root`。

### screenshot - 截图与 capture metadata

```json
{"action": "screenshot"}
{"action": "screenshot", "display": "1234"}
```

成功结果包含 Base64 PNG `data` 和实际捕获信息：

```json
{
  "success": true,
  "error": null,
  "data": "BASE64_PNG",
  "capture": {
    "display_id": "1234",
    "bounds": {"x": 0, "y": 0, "width": 1920, "height": 1080},
    "pixel_width": 3840,
    "pixel_height": 2160
  }
}
```

显式 `display` 必须是非空的当前显示器 ID。未指定时保留平台旧行为：macOS/Windows 捕获主屏，Linux X11 捕获 root 虚拟桌面。`size()` 的旧平台语义不变。`screenshot_region` 的矩形始终使用全局逻辑坐标，不是 display-relative 坐标；跨屏 region 无法可靠对应单屏时省略 `display_id`。所有截图和匹配结果只根据实际 `capture.bounds` 与 PNG 像素尺寸换算，X/Y 缩放比例可以不同。

### find_image - 截图内模板匹配

```json
// 在主屏幕截图中匹配，threshold 默认 0.8
{"action": "find_image", "template": "BASE64_PNG", "threshold": 0.9}

// 仅在指定全局逻辑桌面区域内搜索
{"action": "find_image", "template": "BASE64_PNG", "region": {"x": 100, "y": 50, "width": 800, "height": 600}}

// 仅在指定显示器内搜索；display 与 region 互斥
{"action": "find_image", "template": "BASE64_PNG", "display": "1234"}

// 匹配成功；x/y 是模板左上角的逻辑屏幕坐标，并附带实际 capture metadata
{"success": true, "error": null, "found": true, "x": 320, "y": 180, "width": 48, "height": 24, "score": 0.98, "capture": {"display_id": "1234", "bounds": {"x": 0, "y": 0, "width": 1920, "height": 1080}, "pixel_width": 3840, "pixel_height": 2160}}

// 多尺度、独立 mask、多候选与 opt-in diagnostics
{"action": "find_image", "template": "BASE64_PNG", "mask": "BASE64_MASK_PNG", "scales": [0.75, 1.0, 1.5], "max_matches": 5, "nms_threshold": 0.3, "diagnostics": true}

// 没有超过阈值的匹配
{"success": true, "error": null, "found": false}
```

`template` 必须是 Base64 编码的 PNG。默认仍为 scale 1、threshold 0.8、灰度 NCC、单最佳结果，模板 alpha 继续被忽略，相同得分保留最左上方结果。`threshold` 必须在 `0.0..=1.0` 内，`region` 的宽高必须大于零，`display` 不能为空且不能与 `region` 同时提供。

`scales` 含 1–16 个有限值，每个在 `0.1..=8.0` 内。模板和 mask 使用确定性的双线性缩放；scale 1 直接复用原 raster，相同缩放后尺寸的尺度只计算一次并保留最早输入的 scale。`mask` 是独立 Base64 PNG，尺寸必须等于原模板，灰度 0 排除、非 0 包含，全零 mask 或缩放后全零 mask 返回 `invalid_params`。mask 不使用 alpha 作为额外权重，也不改变旧模板 alpha 的处理方式。

`max_matches` 为 1–100。大于 1 时增加 `matches` 数组，每项包含 `x/y/width/height/score/scale`，第一项与旧顶层最佳字段一致；无匹配时 `found:false` 且 `matches` 为空。候选按 score 降序、y/x、原 scale 输入顺序排序，在截图像素坐标中执行 NMS；IoU **严格大于** `nms_threshold`（默认 0.3，范围 0–1）才抑制，等于阈值保留。`diagnostics:true` 增加有限整数 `scales_attempted` 和 `candidates_evaluated`。

资源限制：template/mask 各自解码后的 Base64 payload 最多 16 MiB、最多 1600 万像素；source 最多 6400 万像素；threshold-passing candidates 最多 100000；扩展路径最多 5 亿估算 template-pixel visits。静态非法或超限请求在 capture 前失败，source 限制在 capture 后、匹配前失败。旧无 mask、单尺度、best-only 路径保留原算法和工作量兼容，不因新预算突然拒绝旧请求。

返回坐标只按实际 capture metadata 中的逻辑 bounds 与 PNG 像素尺寸换算，并加上捕获原点；不会把截图像素与另一次独立屏幕尺寸查询拼接。macOS Retina 下屏幕查询使用逻辑点，截图可能包含更高密度的物理像素。

### wait_for_window / wait_for_element / wait_for_image - 同步确定性等待

```json
{"action": "wait_for_window", "id": "1234", "timeout_ms": 5000, "poll_interval_ms": 100, "diagnostics": true}
{"action": "wait_for_window", "title": "Editor"}
{"action": "wait_for_element", "role": "AXButton", "title": "Submit"}
{"action": "wait_for_image", "template": "BASE64_PNG", "scales": [0.75, 1.0, 1.5], "region": {"x": 0, "y": 0, "width": 800, "height": 600}}
```

三种等待都支持 `timeout_ms`（默认 5000，范围 0–300000）、`poll_interval_ms`（默认 100，范围 1–10000）和 opt-in `diagnostics`。`wait_for_window` 必须且只能提供 `id` 或 `title`；标题精确匹配，同名歧义立即返回 `invalid_params`。`wait_for_element` 复用 `find_ui_element` 的可选 `role`/`title`，任意当前匹配即成功。`wait_for_image` 复用 `find_image` 的模板、阈值、region/display、scales、mask、多候选和 NMS 参数。

等待使用单调时钟并立即首探。零超时只探测一次；每轮失败后在 deadline 到达时超时，sleep 不超过剩余时间，成功或最后一次失败后无 trailing sleep。成功优先于超时。成功结果分别包含单元素 `windows`、当前非空 `elements` 或现有图像匹配字段。超时返回 `success:false`、`error:"timeout"`；图像等待还包含 `found:false` 且不包含匹配坐标。权限、后端错误和同名歧义立即返回，只有条件尚未出现才重试。等待是同步只读操作，不创建 HID 设备。

`diagnostics:true` 增加 `{"attempts":2,"elapsed_ms":100}`，分别记录实际探测次数和单调时钟耗时。图像模板、mask 和匹配选项只准备一次，每轮重新 capture/match；等待 diagnostics 使用 attempts/elapsed 形状，不复用单次匹配的 scales/candidates 形状。

### wait_for - 有界 Condition

```json
{
  "action": "wait_for",
  "condition": {
    "all": [
      {"window": {"id": "42", "exists": true, "title": "Fixture"}},
      {"element": {"target": {"window_id": "42", "role": "button", "name": "Run"}, "exists": true}},
      {"not": {"image": {"template": "BASE64_PNG", "exists": true}}},
      {"cursor": {"x": 100, "y": 200}}
    ]
  },
  "timeout_ms": 5000,
  "poll_interval_ms": 100,
  "diagnostics": true
}
```

Condition 叶节点为 `window`、`element`、`image`、`cursor`，组合器为 `all`、`any`、`not`。组合器子节点不能为空；根节点计为 depth 1，最大 depth 4、总节点数 16。所有 DTO 拒绝未知字段。页面导航等导致的瞬态 `target_stale` 记为 indeterminate，下一次轮询从 native window 重新解析；它不能被 `exists:false` 或 `not` 当成已确认 absence。权限和能力错误仍立即返回，mutation 前的 stale 不会重试或发送输入。

- `window` 必须提供 native `id`，匹配 exact title/app/bounds；`exists` 默认 true，为 false 时不能再提供属性。
- `element.target` 必须包含 `window_id`，并至少包含一个语义 selector：`role`、`native_role`、精确且 case-sensitive 的 `name/value/description`；`depth` 为 1–8，`max_elements` 为 1–1000。本条件只判断存在性，不点击元素。多个匹配可直接证明 presence，但不能证明 absence；无匹配且遍历被截断属于 indeterminate，不能被 `exists:false` 或 `not` 转换为确定真值。Linux 首版没有 AT-SPI scoped element resolver，执行该叶节点会立即返回 `unsupported_platform`。
- `image` 复用 `find_image` 的 template/mask、threshold、region/display、scales、max_matches 和 NMS 参数；`exists` 默认 true。模板与匹配选项只准备一次，每轮重新 capture/match。存在性判断默认 `max_matches:1`，不是 mutation 的唯一候选检查。
- `cursor` 至少提供 `x` 或 `y`，按逻辑桌面坐标精确比较。

`all/any/not` 按三态 match/no-match/indeterminate 求值；indeterminate 不会被 `not` 反转为 match。standalone wait 默认 timeout 5000 ms、poll 100 ms，立即首探并复用上述单调 deadline/sleep 规则。未匹配与 indeterminate 都会继续等待直到 deadline，standalone 超时返回 `timeout`，用于 `act.verify.condition` 时返回 `verification_failed`；权限和后端错误立即返回。Condition 直接查询 provider，不经过 `observe`，因此轮询自身不推进 `state_version`。

在 `act` 中可等价使用：

```json
"verify": {
  "condition": {"element": {"target": {"window_id": "42", "role": "text_field", "name": "Token", "value": "done"}, "exists": true}},
  "timeout_ms": 1000,
  "poll_interval_ms": 50
}
```

`verify.window` 与 `verify.condition` 互斥；旧窗口 verification JSON 的字段和默认值保持不变。独立 Condition wait 成功不返回匹配对象，只返回 `success:true/error:null` 和可选 wait diagnostics。

### window_list - 枚举原生窗口

```json
{"action": "window_list"}
```

```json
{
  "success": true,
  "error": null,
  "windows": [
    {
      "id": "1234",
      "title": "Editor",
      "app": "ExampleApp",
      "bounds": {"x": 100, "y": 80, "width": 1200, "height": 800},
      "display_id": "1234"
    }
  ]
}
```

`id` 是仅在原生窗口生命周期内有效的字符串。不同平台的 ID 格式不同，不应持久化或跨平台解释。`display_id` 按窗口 bounds 与显示器的最大交集或原生 monitor 关联得到；无法可靠关联时省略，不作猜测。

### window_focus / window_minimize / window_maximize / window_close

```json
{"action": "window_focus", "id": "1234"}
{"action": "window_minimize", "title": "Editor"}
```

### window_move / window_resize

```json
{"action": "window_move", "id": "1234", "x": 100, "y": 80}
{"action": "window_resize", "id": "1234", "width": 1200, "height": 800}
```

所有窗口操作必须且只能提供 `id` 或 `title` 之一。标题采用精确匹配；同名窗口有歧义时返回 `invalid_params`，调用方应改用 `id`。移动坐标使用逻辑桌面坐标，缩放宽高必须大于零。除只读的 `window_list` 外，窗口操作会检查 failsafe，并可能改变或关闭真实桌面窗口。macOS 的修改操作依赖 Accessibility 权限；Linux 仅支持 X11/XWayland，不承诺原生 Wayland 窗口管理。

Android 专用的 `back`、`home`、`recents`、`dump_ui`、`find_and_click` 不属于 useHID Desktop 的实现范围；向 Desktop 提交这些动作会返回 `unsupported_action`。反之，Android 实现不应假定支持 Desktop 的鼠标绝对移动、按钮、组合键或截图扩展。

## 实现要求

1. **统一入口**: 实现同步 `execute_json(json)`；CLI `exec` 和批量 `run` 必须复用同一解析与校验路径。
2. **错误处理**: 使用固定错误码与 `message`，成功时显式返回 `"error": null`。
3. **参数验证**: 在创建输入设备前完成可静态检查的参数验证，未知字段与未知枚举值必须拒绝。
4. **兼容策略**: Agent v1 内规范短名和已列出的 `mouse_*` 旧名语义一致。
5. **共享合约**: Rust、CLI、Python、Node 和 Go 使用 `fixtures/agent/v1/contract.json` 做无设备回归测试。

---

## 版本历史

- v1.0 (2026-02-21): 初始版本
- v1.0 (2026-12-16): 明确同步执行、稳定错误码、严格校验、规范短名与旧名兼容策略；补齐坐标点击、长按和 Desktop 滑动语义；增加 `find_image` 与原生窗口管理动作。
- v1.1 (2026-12-17): 增加 `display_list`、截图 `display` 选择器、实际 capture metadata、负 origin 多显示器坐标和窗口 `display_id`；`find_image` 支持显式显示器目标，并保留旧默认捕获行为。
- v1.1 (2026-12-17): `find_image` 增加多尺度、独立 mask、多候选/NMS、diagnostics 和明确资源上限；默认单尺度单最佳结果保持兼容。
- v1.1 (2026-12-17): 增加无副作用 `validate`、同步 `wait_for_window`/`wait_for_image`/`wait_for_element`、稳定 `timeout` 错误码和 attempts/elapsed diagnostics；C ABI 保持版本 1。
- v1.1 (2026-12-17): 增加 State + Action 引擎控制动作 `capabilities`、`preflight`、`observe`、`act`、`cancel`，以及 scoped snapshot、session revision、preconditions、submission/verification/cleanup receipt 和进程内协作取消；旧动作、同步绑定与 C ABI v1 保持兼容。
- v1.1 (2026-12-20): 增加有界、可组合的 `wait_for.condition` 和互斥的 `act.verify.condition`，共享旧等待的 polling scheduler；旧 window verification 与旧 wait 行为保持兼容，C ABI 保持版本 1。
- v1.1 (2026-12-20): 增加 Rust `AgentSession` 专用 worker、FIFO job、bounded replay/TTL、取消与安全关闭；原始 Agent v1 JSON、同步 API、共享 contract fixture 和 C ABI 保持兼容，尚未暴露其他语言异步绑定。
- v1.1 (2026-12-20): Desktop click/type 增加 fresh window-scoped semantic target 和独立 `element_target` capability；targeted type 使用 click-focus-then-type，旧坐标动作与公共 Rust `AgentAction` 保持兼容。
