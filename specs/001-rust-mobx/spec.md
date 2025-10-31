# Feature Specification: 跨端响应式状态管理（类 MobX）

**Feature Branch**: `001-rust-mobx`  
**Created**: 2025-10-30  
**Status**: Draft  
**Input**: User description: "根据当前目录下的 design.md 的描述来用 rust 设计一个跨端的类 mobx 的库"

## User Scenarios & Testing _(mandatory)_

### User Story 1 - 在跨端应用中以最小改动接入响应式状态 (Priority: P1)

作为跨端应用开发者，我希望通过统一的状态模型（observable/computed/reaction 与 batch/action）快速接入，使多端界面在状态变化后自动更新，而无需侵入式改造 UI 层。

**Why this priority**: 这是产品的核心价值，决定是否具备可用的最小可行能力（MVP）。

**Independent Test**: 在示例应用中，创建一个计数器状态作为 observable，派生一个 computed（如双倍值），并通过 reaction 触发 UI 更新；验证多次写入在一个 batch 内仅触发一次刷新。

**Acceptance Scenarios**:

1. Given 初始化一个包含 `count` 的 observable，When 连续三次递增并结束 batch，Then 对应 reaction 仅执行一次且 UI 结果正确。
2. Given 一个基于 `count` 的 computed `double`, When 未改变 `count` 再次读取 `double`, Then 命中缓存且无额外 reaction 触发。

---

### User Story 2 - 在集合与细粒度订阅下保持高性能 (Priority: P2)

作为复杂列表/字典数据的开发者，我希望对集合的键/索引级别进行可观察与订阅，以避免全量重算和无关渲染，保证热点场景下性能稳定。

**Why this priority**: 集合是实际业务的主要数据形态，直接关系到规模化性能与体验。

**Independent Test**: 构造包含 10k observable、5k edges 的依赖图，针对单一索引写入，验证只影响对应派生与 reaction，且 flush 时间符合目标。

**Acceptance Scenarios**:

1. Given 一个包含 1 万项的可观察 Array，When 修改第 5000 项，Then 只有订阅该索引或其派生的数据节点被标记/触发，其他索引不受影响。
2. Given 可观察 Map，When 更新某键值，Then 仅订阅该键的派生或 reaction 被影响，键集合订阅按照等价性策略正确触发或不触发。

---

### User Story 3 - 可视化追踪与问题定位 (Priority: P3)

作为框架使用者，我希望能够导出依赖图与追踪事件（track/invalidate/flush/computed_eval），以便快速定位性能瓶颈与错误时序。

**Why this priority**: 可观测性是质量保障与性能优化的必要能力。

**Independent Test**: 启用 tracing 后执行一段标准交互，导出 DOT/JSON 依赖图与事件序列，人工检查与自动脚本验证二者的一致性与完整性。

**Acceptance Scenarios**:

1. Given 启用 tracing 并进行一次 batch 写入，When 完成 flush，Then 追踪中包含写入 → 失效 → 入队 → 执行顺序且无重复执行记录。
2. Given 导出依赖图，When 导入到可视化工具，Then 可见节点/边数量与实际构造一致，拓扑序满足上游先于下游的执行约束。

### Edge Cases

- 写入期间发生重入：在 reaction/effect 内再次写入导致的两轮次执行顺序如何保证不变量 I3/I4/I5。
- 循环依赖：派生 A 依赖 B，B 间接依赖 A，如何检测与中止（开发态）。
- 大批量写入：在嵌套 batch 下的 flush 边界与去重策略正确性。
- 深度等价比较：deep 策略下的性能退化与可配置上限。
- 订阅资源回收：liveness 降至 0 的节点何时清理，以及快照/回放期间的生命周期处理。

## Requirements _(mandatory)_

### Functional Requirements

- **FR-001**: 提供统一的依赖图 `Graph` 概念，支持 `Observable`、`Computed`、`Reaction`、`Edge` 的创建、销毁与查询。
- **FR-002**: 支持读路径自动建边、写路径标记失效与按边传播；无读则无依赖（I1）。
- **FR-003**: 支持惰性与缓存的 `Computed`，基于依赖版本命中缓存；按等价性策略决定是否继续触发下游（reference/shallow/deep/custom）。
- **FR-004**: 提供 `batch/action` 语义；批内多次写入至多触发一次 reaction 执行（I3）。
- **FR-005**: 反应执行队列具备去重与拓扑/层序执行，保证上游先于下游与单轮次不重复执行（I4/I5）。
- **FR-006**: 集合建模：Array/Map/Set 支持键/索引级别的可观察单元与订阅粒度控制，避免全容器订阅。
- **FR-007**: 等价性策略可配置（reference 默认、shallow、deep、custom），并可在实体/字段/集合层级进行覆盖。
- **FR-008**: 提供可插拔调度器抽象（schedule/cancel/is_scheduled），以适配各宿主环境的“微任务/主线程”时机。
- **FR-009**: 提供快照导出/导入（全量，后续可扩展增量），用于调试与时间旅行；校验 schema/hash 一致性。
- **FR-010**: 提供可观测性事件（track/invalidate/flush/computed_eval）与依赖图导出（DOT/JSON）；可配置日志级别与开销开关。
- **FR-011**: FFI 边界暴露不透明句柄与 Host 回调注册；支持同步/异步回调与完成通知；错误模型一致可映射到宿主异常/Rejected Promise。
- **FR-012**: 提供资源回收/处置机制，包括句柄 dispose、弱引用断环与泄漏检测测试钩子。
- **FR-013**: 提供性能与容量保护：最大边数/队列长度/轮次上限、循环检测阈值等可配置项。
- **FR-014**: 提供单元/模型/集成测试基座与基准测试场景（微/宏基准）。
- **FR-015**: 首批平台与优先级：JS/WebAssembly 优先，其次 Dart/Flutter，随后 iOS/Android 原生；按此顺序提供调度器适配与绑定接口约束。
- **FR-016**: 并发阶段目标：首个里程碑仅交付单线程 MVP（UI/主线程）模型，暂不实现跨线程写入 → 主线程 flush，但预留调度与元数据扩展点。
- **FR-017**: 快照默认格式：默认使用 JSON（文本）以便调试，支持可选二进制（如 MsgPack）插件；导入时进行 schema/hash 校验，格式不匹配需明确错误并拒绝加载。

### Key Entities _(include if feature involves data)_

- **Graph**: 运行时全局依赖图的调度者与仓库；管理节点、边、调度、追踪与快照接口。
- **Node**: 统一节点抽象，包含版本/脏标记/依赖与被观察者集合/等价性策略/活跃度等元信息。
- **Observable**: 可观察信号（标量、结构体字段、集合键/索引单元）；读建边，写触发。
- **Computed**: 纯派生、惰性与缓存；按依赖版本决定是否重算，按等价性决定是否传播。
- **Reaction**: 副作用/渲染触发点，仅在被观察时活跃；支持防抖/节流策略与处置。
- **Scheduler**: 抽象出调度时机与队列操作；用于统一多宿主环境时序。
- **HostRegistry**: 宿主回调注册与调用桥，支持异步完成回传与错误映射。

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: 在包含 10k observable、5k edges 的依赖图上，单次无重算 flush 用时 ≤ 1 ms（开发机基准）。
- **SC-002**: 在一次 batch 内进行 100 次写入，触发的 reaction 执行次数 ≤ 1 次，且 UI 结果正确。
- **SC-003**: 在典型列表热点场景中，单键/索引写入仅影响必要订阅，避免全量重算；渲染抖动不可感知（主观体验“瞬时”）。
- **SC-004**: Tracing 日志与导出的依赖图在事件顺序与节点/边计数上与实际行为一致（脚本可验证）。
- **SC-005**: 快照导出/导入往返后，应用状态与派生结果与原始一致；不一致时给出明确错误并拒绝加载。
- **SC-006**: 资源处置后无可达环与泄漏（自动/半自动检测通过）。

## Assumptions

- A1: 首个里程碑以单线程 MVP 为交付目标，后续扩展并发能力。
- A2: 依赖图、建边/失效/传播与批处理语义以 design.md 的不变量与算法语义为准。
- A3: 规范不绑定具体 UI 框架或宿主语言特性，绑定层负责映射语义调用。

## Out of Scope

- O1: 内置任何 UI 框架细节（组件系统、模板语法等）。
- O2: 除序列化/快照外的网络/RPC 能力与协议。
- O3: 直接暴露宿主语言级特性（如 JS Proxy）；由绑定层/代码生成解决。
