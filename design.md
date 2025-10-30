跨端统一状态管理：Rust 核心设计说明（v0.1）

0. 范围与不做的事
 • 范围：响应式引擎（依赖图、observable/computed/reaction、action/batch）、调度抽象、等价性策略、集合支持、FFI/Host 回调、快照/回放、Tracing。
 • 非目标：不内置任何 UI 框架细节；不内置序列化以外的网络/RPC；不绑定某端语言语法（如 JS Proxy）——这些交给绑定层与 codegen。

⸻

1. 核心目标与原则
 1. 确定性：相同输入与调度配置 → 相同的重算/渲染顺序。
 2. 可组合：observable/computed/reaction 都是统一图上的节点，算法一处实现。
 3. 可验证：强不变量（见 §2.4）、可视化追踪（§8）、快照回放（§7）。
 4. 可移植：Scheduler 可插拔（JS/Dart/iOS/Android/…），FFI 边界稳定。
 5. 渐进并发：先单线程（UI 线程）版本，后续无痛扩展到多线程（见 §5）。

⸻

2. 运行时模型

2.1 组件
 • Graph：运行时全局依赖图的调度者与仓库。
 • Node（统一抽象）
 • Observable：可观察信号（标量、结构体字段、集合项/键级别）。
 • Computed：纯派生，惰性 + 缓存 + 等价性策略。
 • Reaction：副作用/渲染触发点（仅在被观察时活跃）。
 • Edge：依赖边（从 derivation → observable）。读时建边，写时按边传播。

2.2 状态与元信息
 • dirty：派生是否失效。
 • version/epoch：节点或其依赖最近改变的序号。
 • deps / observers：依赖与被谁观察；支持快速清理/重建。
 • equals policy：reference | shallow | deep | custom。
 • liveness：活跃计数（被谁观察）；0 时可挂起或被回收。

2.3 事件与调度
 • 读路径：在“跟踪期（tracking）”读取 observable → 记录边。
 • 写路径：写 observable → 标记依赖它的 derivations 为 dirty → 入队待调度。
 • Flush：在 batch 结束或调度器时机到来时，一次性执行待运行的 reactions；computed 在下次读取时重评估。

2.4 核心不变量
 • I1：读建边、写触发（无读就无依赖）。
 • I2：最小重算（只重算受影响的派生）。
 • I3：批处理原子性（一个 batch 内多次写 → ≤1 次 reaction 执行/渲染）。
 • I4：无重复执行（单个 flush 轮次对同一 reaction 至多执行一次）。
 • I5：拓扑序执行（上游先于下游；避免脏读与震荡）。

⸻

3. 算法与行为语义

3.1 依赖跟踪（tracking）
 • 进入 derivation 的 track 区间时，Graph 持有“当前 derivation 栈顶”。
 • 任何 observable 的读取都会将当前 derivation登记为观察者，并把该 observable 记录到 derivation 的 deps。
 • track 结束：对比新旧 deps，清理废弃依赖，保持图稀疏。

3.2 失效与传播（invalidation）
 • 写 observable：
 • 标记其直接观察者 derivations 为 dirty；
 • 若观察者是 computed，仅标 dirty 不入执行队列；
 • 若观察者是 reaction，入待执行队列（去重）。
 • 多层派生：传播继续向下游扩散，但不立即重算 computed，直到有人读。

3.3 计算与缓存（computed）
 • 惰性：首次被读或有观察者订阅时求值。
 • 缓存：记录依赖版本；若依赖未变，直接返回缓存。
 • 等价性：重算后按策略比较，未变则不继续触发下游 reaction。

3.4 批处理与事务（batch/action）
 • batch_depth += 1 进入；退出时 -= 1。
 • 当 batch_depth == 0 时才触发 flush。
 • 允许嵌套 batch；外层关闭时统一 flush。

3.5 反应执行（reactions）
 • 统一队列（可双端队列或轮次数组）+ 去重。
 • 拓扑序/层序执行：优先级由依赖深度或时间戳确定，确保上游先执行。
 • 可选防抖/节流（按 reaction 级别配置，面向 UI）。

3.6 循环与震荡防护
 • Flush 轮次计数 + 重入检测。
 • 循环检测：同一轮次内同一 reaction 连续入队超过阈值 → 报错/中止（开发态）；
 • 建议在 DSL/生成端提供“写入期间禁止读写某区段”的静态提示。

⸻

4. 数据与集合建模

4.1 标量/结构体
 • 支持原生标量与复合类型；结构体字段可独立成为 observable 单元（细粒度）。

4.2 集合（Array / Map / Set）
 • 键/索引级别的 observable：
 • Array：长度、每个索引、切片派生（如 map/filter 的可观测包装）。
 • Map/Set：键集合、单键值。
 • 避免“全容器订阅”；订阅粒度可控。

4.3 等价性策略
 • reference（默认）：引用相等。
 • shallow：顶层字段逐一比较（对列表/对象不递归）。
 • deep：深度结构比较（谨慎使用）。
 • custom：由绑定层/DSL 指定 named comparator，核心调用策略接口。

⸻

5. 并发与线程模型

5.1 版本 1（单线程 UI）
 • 所有读写、调度、flush 在同一线程（UI/主线程）执行。
 • 最小复杂度，适合先落地 RN/Flutter。

5.2 版本 2（跨线程写入 → 主线程 flush）
 • 写入可在工作线程；写入仅做原子标记 + 入跨线程队列；
 • 主线程调度器合并并 flush；
 • Node/Derivation 元数据使用 Arc + 内部锁/原子；
 • Reaction 执行始终在主线程。

5.3 版本 3（多图/域隔离）
 • 为重计算任务或预计算派生，支持后台图（只读/不可见），最终合并到主图；
 • 需要版本戳与合并策略，属于高级阶段。

⸻

6. 调度器（Scheduler）抽象
 • Trait：schedule_flush(fn), is_scheduled(), cancel_if_needed()。
 • 适配器：
 • JS：queueMicrotask/Promise.then（JSI/N-API 调用）。
 • Dart：scheduleMicrotask。
 • iOS：DispatchQueue.main.async。
 • Android：Handler(Looper.getMainLooper()).post。
 • 策略：默认 microtask；可在 DSL/生成物对单个 action/reaction 覆盖为 main/custom。

⸻

7. 序列化、快照与回放
 • 序列化格式：默认 MsgPack（可插拔）；统一类型映射。
 • 快照：导出所有 observable 值（含 stable_id 与版本），可选择增量模式。
 • 回放：按顺序喂入写入事件流，或直接装载状态；用于 Debug、复现、时间旅行。
 • 校验：快照里嵌入 schema_hash（由 DSL 生成），不一致拒绝载入。

⸻

8. 可观测性与 DevTools
 • Tracing 事件：
 • track_start/track_end（依赖重建时长）
 • invalidate（谁写了谁）
 • flush_cycle（队列长度、执行顺序）
 • computed_eval（命中/未命中缓存）
 • 导出依赖图：节点列表、边（derivation→observable），可输出 DOT/JSON，便于可视化。
 • 日志级别：off | error | warn | info | debug | trace。
 • 开销控制：Tracing 在 release 默认关闭；Debug 构建可按模块启用。

⸻

9. FFI/Host 回调与跨端调用

9.1 句柄与内存
 • 向外暴露不透明句柄（u64/usize），避免跨端直接持有 Rust 指针。
 • 所有句柄支持 dispose；支持弱引用以打破环。

9.2 Host 函数注册
 • HostRegistry：name → 回调（JS/Dart/Native）；
 • Reaction/Action 内可调用 Host 函数（同步/异步）；
 • 异步：核心返回 PendingCallId，完成后通过 Scheduler 回调 resolve。

9.3 错误模型
 • 运行时错误以 Result<T, Error> 表示，FFI 侧映射为异常/Rejected Promise。
 • 错误包含 kind、message、可选 backtrace（debug）。

⸻

10. API 设计（概念级，无实现细节）
 • Graph：创建/销毁；注册调度器；快照/回放；导出依赖图。
 • Observable：构造（标量/字段/集合项）；读（用于内部跟踪）；写（触发失效）。
 • Computed：构造（读取闭包、等价性策略）；显式 get() 触发惰性计算。
 • Reaction：构造（track_expr + effect）；dispose()；节流/防抖策略。
 • Batch/Action：begin/end；辅助 run_in_action（绑定层包装跨端异步）。
 • Scheduler：平台注入。

所有上面能力只暴露语义调用（例如“写入”“开始跟踪”），绑定层负责把语言语义（JS Proxy/Dart getter）映射成这些调用。

⸻

11. 性能指标与基准
 • 目标
 • 10k observable、5k edges 的图：单次 flush ≤ 1ms（无重算命中）；
 • 批处理 100 次写入 → ≤ 1 次 reaction 执行；
 • computed 缓存命中率 ≥ 95% 的情况下，总体 CPU 开销可忽略。
 • 基准集
 • 微基准：读/写/track/flush；
 • 宏基准：TodoMVC（深层组件树、热点列表滚动）、大 Map 局部变更。
 • 工具：criterion（Rust）、自定义 trace 采样。

⸻

12. 安全与健壮性
 • 内存：避免跨端环；Disposable/Weak；泄漏检测（测试钩子）。
 • 重入：在 reaction/effect 内写入时，仍然满足 I3/I4/I5；必要时分两轮次执行。
 • Panic 边界：FFI 边界捕获 panic，转化为错误返回。
 • 资源配额：可配置最大边数/队列长度/轮次上限，防止滥用。

⸻

13. 测试与验证计划
 • 单元：跟踪/失效/缓存/等价性/批处理/调度。
 • 模型验证：QuickCheck/Proptest 随机图变更 → 验证不变量（I1–I5）。
 • 集成：JS/Dart 绑定回调正确性、异步跨端时序一致性。
 • 回归：真实业务场景脚本（批量写入、长链派生、集合热点）。
 • 可视化验证：依赖图导出 + 渲染；人工巡检关键路径。

⸻

14. 版本化与兼容策略
 • 核心 API 语义稳定：以 minor 发布新功能；破坏性更改以 major 发布。
 • Schema Hash：与 DSL 同步；运行时校验。
 • 特性开关：Feature flags 控制集合精细粒度、深度等价、循环检测强度等。

⸻

15. 路线图（Rust 核心优先）

Phase 1：单线程 MVP（3–4 周）
 • Graph/Observable/Computed/Reaction/Batch/Scheduler（单线程）
 • 集合：Array 基础、Map 键级别
 • 等价性：reference/shallow
 • 快照导出/导入（全量）
 • Tracing 基础（debug）
 • 基准与单测通过

Phase 2：跨端桥与一致性（2–3 周）
 • FFI 边界与句柄稳定化、HostRegistry
 • JS/Dart 调度器适配；schema_hash 校验
 • 部分压测：异步批处理、长链派生

Phase 3：进阶能力（3–4 周）
 • 等价性 deep/custom；Set 完整
 • 反抖/节流策略、拓扑/层序执行优化
 • 增量快照；依赖图可视化导出
 • 循环检测与防抖动策略完善

Phase 4：并发与工具（后续）
 • 跨线程写入 → 主线程 flush
 • DevTools 协议（timeline/edges）
 • 背景图与合并（如需）


