# Implementation Plan: 跨端响应式状态管理（类 MobX）

- Branch: `001-rust-mobx`
- Spec: `specs/001-rust-mobx/spec.md`
- Created: 2025-10-30
- Scope alignment:
  - 首批平台顺序：JS/WebAssembly → Dart/Flutter → iOS/Android 原生（FR-015）
  - 并发：首个里程碑仅单线程 MVP（FR-016）
  - 快照：默认 JSON，提供二进制插件（FR-017）

## 目标与非目标
- 目标：交付单线程 MVP 的响应式核心（Graph/Observable/Computed/Reaction/Batch/Scheduler 抽象）、集合细粒度订阅、等价性策略（reference/shallow）、快照 JSON、Tracing 基础、JS/WASM 适配。
- 非目标：UI 框架集成细节、网络/RPC、跨线程写入、深度等价/自定义比较（延后）、原生 iOS/Android 首发。

## 里程碑与交付

### M1: Rust 单线程 MVP（核心运行时）
- 内容
  - Graph/Node/Edge 元模型与不变量（I1–I5）
  - Observable/Computed/Reaction 核心算法（跟踪/失效/缓存/去重/拓扑序）
  - Batch/Action（嵌套与原子 flush）
  - 集合支持：Array（长度/索引）、Map（键集合/键值）
  - 等价性：reference、shallow；策略可覆写点
  - 快照导出/导入：JSON（含 schema/hash 校验）
  - Tracing 基础事件与开关（debug 可用）
  - 基准与单测（微/宏）：计数器、列表热点
- 验收
  - 对齐 SC-001/002/003/004/005；FR-001..FR-014 达成
- 产物
  - `crates/reaction_core`（库）+ `examples/counter`、`examples/list_hotspot`
- 估算：2–3 周

### M2: JS/WASM 绑定与调度器适配（首发平台）
- 内容
  - Scheduler 适配（microtask）与桥接 API（FFI 句柄、不透明 id）
  - HostRegistry 最小实现（同步/异步回调，错误映射）
  - WASM 打包与 NPM 发布脚手架（不含框架绑定）
  - 示例：TodoMVC（最小 UI，验证 batch/订阅粒度）
- 验收
  - 覆盖 FR-008/FR-010/FR-011 在 JS/WASM 侧的可用性；User Story 1/2/3 跑通
- 产物
  - `crates/reaction_wasm`、`examples/web_todomvc`
- 估算：1–2 周（与 M1 尾声交叠可行）

### M3: Dart/Flutter 调度器与绑定雏形
- 内容
  - Scheduler 适配（scheduleMicrotask）
  - 最小绑定演示（计数器、列表）
- 验收
  - 跑通 User Story 1 的等价功能，集合示例至少 1 个
- 估算：1 周

### M4: iOS/Android 原生（占位，低优先）
- 内容
  - iOS `DispatchQueue.main.async`、Android `Handler.post` 适配
  - 仅最小演示工程（无 UI 框架集成）
- 估算：1–2 周（按需要排期）

## 任务分解（选摘）

- Core Runtime（M1）
  - 建模与存储：节点 id、版本、脏标记、deps/observers、liveness
  - 跟踪/失效/传播：读建边、写标记、派生层级传播策略
  - Computed：依赖版本缓存、等价性策略、惰性求值
  - Reaction：入队去重、拓扑/层序执行、防抖/节流接口预留
  - Batch/Action：嵌套计数、flush 边界、重入与轮次保护
  - 集合：Array（len/idx）、Map（keys/key），订阅粒度与等价性
  - 快照：JSON 序列化、schema/hash 校验、往返测试
  - Tracing：事件数据结构、采样与开关、导出接口
  - 测试：单元（属性测试/Proptest）、集成（示例）、基准（criterion）

- JS/WASM（M2）
  - 调度器桥：注册/取消/已调度检查
  - FFI 句柄层：u64/usize、不透明 dispose
  - HostRegistry：注册、调用、异步完成回传
  - 打包：wasm-bindgen/工具链、npm 包构建
  - 示例 & 文档：快速上手、批处理/集合/追踪演示

- Flutter（M3）
  - 调度器：scheduleMicrotask 适配
  - 绑定：最小 API 演示

## FR/SC 映射
- FR-001..FR-007 → M1 核心；SC-001/002/003
- FR-008 → M2/M3/M4 分平台适配；SC-002（体验层面）
- FR-009 → M1 快照；SC-005
- FR-010 → M1 Tracing；SC-004
- FR-011 → M2 HostRegistry（JS/WASM 首发）
- FR-012/013 → M1 资源与保护项
- FR-014 → M1 测试与基准
- FR-015 → 平台顺序体现在 M2→M3→M4
- FR-016 → 单线程范围体现在 M1；并发扩展点记录
- FR-017 → 快照策略体现在 M1

## 验收清单（阶段性）
- M1
  - flush 无重算 ≤ 1ms（10k/5k 图）
  - 100 次写入批处理 ≤ 1 次 reaction 执行
  - 列表热点仅影响必要订阅
  - 追踪与依赖图一致性校验通过
  - 快照往返一致，错误输入严格拒绝
- M2
  - JS/WASM 示例项目稳定跑通，microtask 调度正确
  - NPM 包安装与最小示例在 10 分钟内可启动
- M3
  - Flutter 示例项目可运行，计数器与列表示例正确

## 风险与缓解
- 集合细粒度带来的复杂度上升 → 先覆盖 Array/Map 常用子集，设计一致 API；深度等价延后
- 拓扑/层序执行在极端图形下的抖动 → 基于层序与轮次阈值的保护；属性测试覆盖
- WASM/打包问题 → 采用稳定工具链与 CI 示例验证
- 性能指标不达标 → 建立微基准曲线，早期回归门限，剖析热点（trace 标签）

## 依赖与路线
- 工具：criterion、wasm-bindgen（或等价）、Proptest
- CI：最小流水线（构建、单测、示例启动）
- 文档：快速开始、概念、示例走查

## 推出与回滚
- 版本化：SemVer；核心 API 语义稳定
- 回滚策略：特性开关与可回退发布；快照 schema/hash 防错加载
