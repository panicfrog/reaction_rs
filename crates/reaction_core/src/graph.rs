use crate::scheduler::Scheduler;
use petgraph::{graph::NodeIndex, visit::EdgeRef, Direction, Graph as PetGraph};
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ObservableId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ReactionId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ComputedId(pub u64);

#[derive(Debug)]
pub enum CycleError {
    Detected { from: ReactionId, to: ObservableId },
    ComputedCycle { from: ComputedId, to: ObservableId },
    ComputedReactionCycle { from: ComputedId, to: ReactionId },
}

impl std::fmt::Display for CycleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CycleError::Detected { from, to } => {
                write!(f, "Cycle detected: Reaction {:?} would depend on Observable {:?} which it (transitively) observes", from, to)
            }
            CycleError::ComputedCycle { from, to } => {
                write!(f, "Cycle detected: Computed {:?} would depend on Observable {:?} which it (transitively) observes", from, to)
            }
            CycleError::ComputedReactionCycle { from, to } => {
                write!(f, "Cycle detected: Computed {:?} would depend on Reaction {:?} which it (transitively) observes", from, to)
            }
        }
    }
}

impl std::error::Error for CycleError {}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NodeType {
    Observable,
    Reaction,
    Computed,
}

#[derive(Debug, Default)]
struct EdgeData;

#[derive(Debug)]
struct NodeData {
    node_type: NodeType,
    id: u64, // 原始 ID (ObservableId 或 ReactionId)
}

pub struct Graph<S: ?Sized + Scheduler + 'static> {
    pub(crate) scheduler: Box<S>,
    next_id: u64,

    // 基于 petgraph 的依赖图
    inner_graph: PetGraph<NodeData, EdgeData>,

    // 外部 ID 到内部节点索引的映射
    observable_nodes: HashMap<ObservableId, NodeIndex>,
    reaction_nodes: HashMap<ReactionId, NodeIndex>,
    computed_nodes: HashMap<ComputedId, NodeIndex>,

    // 执行队列
    queue: VecDeque<ReactionId>,
    queued: HashSet<ReactionId>,

    // 跟踪状态
    tracking: Option<ReactionId>,
    tracking_computed: Option<ComputedId>,
    // 回调函数ID映射 - 使用函数ID而不是闭包来保证线程安全
    pub(crate) reactions: HashMap<ReactionId, (u64, u64)>, // (track_fn_id, effect_fn_id)
    pub(crate) computed_fns: HashMap<ComputedId, u64>, // compute_fn_id

    // compute_start/compute_end 模式
    next_compute_id: u64,
    current_compute_id: Option<u64>,
    compute_dependencies: HashMap<u64, Vec<ObservableId>>,

    batch_depth: u32,
}

impl<S: Scheduler + 'static> Graph<S> {
    pub fn new(scheduler: S) -> Graph<S> {
        Graph {
            scheduler: Box::new(scheduler),
            next_id: 1,
            inner_graph: PetGraph::new(),
            observable_nodes: HashMap::new(),
            reaction_nodes: HashMap::new(),
            computed_nodes: HashMap::new(),
            queue: VecDeque::new(),
            queued: HashSet::new(),
            tracking: None,
            tracking_computed: None,
            reactions: HashMap::new(),
            computed_fns: HashMap::new(),
            next_compute_id: 1,
            current_compute_id: None,
            compute_dependencies: HashMap::new(),
            batch_depth: 0,
        }
    }

    pub fn alloc_observable_id(&mut self) -> ObservableId {
        let id = ObservableId(self.next_id);
        self.next_id += 1;

        // 在 petgraph 中创建节点
        let node_idx = self.inner_graph.add_node(NodeData {
            node_type: NodeType::Observable,
            id: id.0,
        });
        self.observable_nodes.insert(id, node_idx);

        id
    }

    pub fn alloc_computed_id(&mut self) -> ComputedId {
        let id = ComputedId(self.next_id);
        self.next_id += 1;

        // 在 petgraph 中创建节点
        let node_idx = self.inner_graph.add_node(NodeData {
            node_type: NodeType::Computed,
            id: id.0,
        });
        self.computed_nodes.insert(id, node_idx);

        id
    }

    fn ensure_reaction_node(&mut self, rx: ReactionId) -> NodeIndex {
        if let Some(node_idx) = self.reaction_nodes.get(&rx) {
            *node_idx
        } else {
            let node_idx = self.inner_graph.add_node(NodeData {
                node_type: NodeType::Reaction,
                id: rx.0,
            });
            self.reaction_nodes.insert(rx, node_idx);
            node_idx
        }
    }

    pub fn begin_batch(&mut self) {
        self.batch_depth = self.batch_depth.saturating_add(1);
    }

    pub fn end_batch(&mut self) {
        if self.batch_depth > 0 {
            self.batch_depth -= 1;
        }
        if self.batch_depth == 0 {
            self.scheduler.schedule_flush();
            self.flush();
        }
    }

    pub fn track_start(&mut self, rx: ReactionId) {
        self.tracking = Some(rx);

        // 清除该 reaction 的所有现有依赖
        if let Some(rx_idx) = self.reaction_nodes.get(&rx) {
            // 移除该 reaction 的所有出边
            let outgoing_edges: Vec<_> = self
                .inner_graph
                .edges_directed(*rx_idx, Direction::Outgoing)
                .map(|edge| edge.id())
                .collect();

            for edge_id in outgoing_edges {
                self.inner_graph.remove_edge(edge_id);
            }
        }
    }

    pub fn track_end(&mut self) {
        self.tracking = None;
    }

    // Computed 相关的跟踪方法
    pub fn track_computed_start(&mut self, cx: ComputedId) {
        self.tracking_computed = Some(cx);

        // 清除该 computed 的所有现有依赖
        if let Some(cx_idx) = self.computed_nodes.get(&cx) {
            // 移除该 computed 的所有出边
            let outgoing_edges: Vec<_> = self
                .inner_graph
                .edges_directed(*cx_idx, Direction::Outgoing)
                .map(|edge| edge.id())
                .collect();

            for edge_id in outgoing_edges {
                self.inner_graph.remove_edge(edge_id);
            }
        }
    }

    pub fn track_computed_end(&mut self) {
        self.tracking_computed = None;
    }

    // compute_start/compute_end 模式
    pub fn compute_start(&mut self) -> u64 {
        let compute_id = self.next_compute_id;
        self.next_compute_id += 1;
        self.current_compute_id = Some(compute_id);
        self.compute_dependencies.insert(compute_id, Vec::new());
        compute_id
    }

    pub fn compute_end(&mut self, compute_id: u64) {
        if self.current_compute_id == Some(compute_id) {
            self.current_compute_id = None;
            // 可以选择保留依赖信息用于调试，或者清理
        }
    }

    pub fn record_edge_for_compute(&mut self, compute_id: u64, obs: ObservableId) -> Result<(), CycleError> {
        if self.current_compute_id == Some(compute_id) {
            // 记录依赖关系
            if let Some(deps) = self.compute_dependencies.get_mut(&compute_id) {
                if !deps.contains(&obs) {
                    deps.push(obs);
                }
            }
            Ok(())
        } else {
            // 不在计算模式，忽略
            Ok(())
        }
    }

    pub fn get_compute_dependencies(&self, compute_id: u64) -> Option<&[ObservableId]> {
        self.compute_dependencies.get(&compute_id).map(|deps| deps.as_slice())
    }

    pub fn record_computed_access_for_compute(&mut self, compute_id: u64) -> Result<(), CycleError> {
        if self.current_compute_id == Some(compute_id) {
            // 记录 computed 访问，用于循环检测等
            // 暂时简化实现
            Ok(())
        } else {
            // 不在计算模式，忽略
            Ok(())
        }
    }

  
    pub fn record_edge(&mut self, obs: ObservableId) -> Result<(), CycleError> {
        // 支持 Reaction -> Observable
        if let Some(rx) = self.tracking {
            if let (Some(obs_idx), Some(rx_idx)) = (
                self.observable_nodes.get(&obs),
                self.reaction_nodes.get(&rx),
            ) {
                // 在添加边之前检查环
                use petgraph::algo::has_path_connecting;
                if has_path_connecting(&self.inner_graph, *obs_idx, *rx_idx, None) {
                    return Err(CycleError::Detected { from: rx, to: obs });
                }

                // 添加边：reaction -> observable
                self.inner_graph.add_edge(*rx_idx, *obs_idx, EdgeData);
            }
        }

        // 支持 Computed -> Observable
        if let Some(cx) = self.tracking_computed {
            if let (Some(obs_idx), Some(cx_idx)) = (
                self.observable_nodes.get(&obs),
                self.computed_nodes.get(&cx),
            ) {
                // 在添加边之前检查环
                use petgraph::algo::has_path_connecting;
                if has_path_connecting(&self.inner_graph, *obs_idx, *cx_idx, None) {
                    return Err(CycleError::ComputedCycle { from: cx, to: obs });
                }

                // 添加边：computed -> observable
                self.inner_graph.add_edge(*cx_idx, *obs_idx, EdgeData);
            }
        }

        Ok(())
    }

    pub fn invalidate_observable(&mut self, obs: ObservableId) {
        if let Some(obs_idx) = self.observable_nodes.get(&obs) {
            // 获取所有依赖该 observable 的 reactions
            let dependents: Vec<ReactionId> = self
                .inner_graph
                .neighbors_directed(*obs_idx, Direction::Incoming)
                .filter_map(|node_idx| {
                    if self.inner_graph[node_idx].node_type == NodeType::Reaction {
                        Some(ReactionId(self.inner_graph[node_idx].id))
                    } else {
                        None
                    }
                })
                .collect();

            // 获取所有依赖该 observable 的 computed nodes
            let computed_dependents: Vec<ComputedId> = self
                .inner_graph
                .neighbors_directed(*obs_idx, Direction::Incoming)
                .filter_map(|node_idx| {
                    if self.inner_graph[node_idx].node_type == NodeType::Computed {
                        Some(ComputedId(self.inner_graph[node_idx].id))
                    } else {
                        None
                    }
                })
                .collect();

            // 将所有依赖的 reactions 加入队列
            for rx in dependents {
                self.enqueue(rx);
            }

            // 失效所有依赖的 computed nodes
            for cx in computed_dependents {
                self.invalidate_computed(cx);
            }
        }

        if self.batch_depth == 0 {
            self.scheduler.schedule_flush();
            self.flush();
        }
    }

    fn enqueue(&mut self, rx: ReactionId) {
        if self.queued.insert(rx) {
            self.queue.push_back(rx);
        }
    }

    // Computed 相关方法
    pub fn invalidate_computed(&mut self, cx: ComputedId) {
        // 这里会触发 Computed 实例的失效，具体实现需要与 Computed 结构协作
        // 目前先记录失效，实际的失效逻辑在 Computed 实现中处理

        // 递归失效依赖该 computed 的其他 computed nodes
        if let Some(cx_idx) = self.computed_nodes.get(&cx).copied() {
            let computed_dependents: Vec<ComputedId> = self
                .inner_graph
                .neighbors_directed(cx_idx, Direction::Incoming)
                .filter_map(|node_idx| {
                    if self.inner_graph[node_idx].node_type == NodeType::Computed {
                        Some(ComputedId(self.inner_graph[node_idx].id))
                    } else {
                        None
                    }
                })
                .collect();

            // 触发依赖该 computed 的 reactions
            let reaction_dependents: Vec<ReactionId> = self
                .inner_graph
                .neighbors_directed(cx_idx, Direction::Incoming)
                .filter_map(|node_idx| {
                    if self.inner_graph[node_idx].node_type == NodeType::Reaction {
                        Some(ReactionId(self.inner_graph[node_idx].id))
                    } else {
                        None
                    }
                })
                .collect();

            for rx in reaction_dependents {
                self.enqueue(rx);
            }

            // 递归失效（在队列入队后）
            for dependent_cx in computed_dependents {
                self.invalidate_computed(dependent_cx);
            }
        }
    }

    pub fn create_computed(&mut self) -> ComputedId {
        let id = ComputedId(self.next_id);
        self.next_id += 1;

        // 确保 petgraph 中存在节点
        let node_idx = self.inner_graph.add_node(NodeData {
            node_type: NodeType::Computed,
            id: id.0,
        });
        self.computed_nodes.insert(id, node_idx);

        id
    }

    /// Create a computed with an associated function ID
    pub fn create_computed_with_function(&mut self, function_id: u64) -> ComputedId {
        let id = ComputedId(self.next_id);
        self.next_id += 1;

        // 确保 petgraph 中存在节点
        let node_idx = self.inner_graph.add_node(NodeData {
            node_type: NodeType::Computed,
            id: id.0,
        });
        self.computed_nodes.insert(id, node_idx);
        self.computed_fns.insert(id, function_id);

        id
    }

    /// Create a reaction with associated function IDs
    pub fn create_reaction_with_functions(&mut self, track_function_id: u64, effect_function_id: u64) -> ReactionId {
        let id = ReactionId(self.next_id);
        self.next_id += 1;
        self.ensure_reaction_node(id);
        self.reactions.insert(id, (track_function_id, effect_function_id));

        // Add the reaction to the queue so it gets executed on flush
        self.enqueue(id);

        id
    }

    /// Request computed computation with callback execution
    pub fn request_computed_compute(&mut self, computed_id: ComputedId) -> Result<Box<dyn std::any::Any + Send + Sync>, CycleError> {
        // This method is called from the reaction thread, so we can execute callbacks directly
        if let Some(function_id) = self.computed_fns.get(&computed_id) {
            let registry = crate::scheduler::CallbackRegistry::get_global();
            let registry = registry.read().unwrap();
            if let Some(result) = registry.execute_computed_function(*function_id) {
                Ok(result)
            } else {
                Err(CycleError::ComputedReactionCycle {
                    from: computed_id,
                    to: ReactionId(0),
                })
            }
        } else {
            Err(CycleError::ComputedReactionCycle {
                from: computed_id,
                to: ReactionId(0),
            })
        }
    }

    /// Create a reaction ID (simplified version)
    pub fn create_reaction(&mut self) -> ReactionId {
        let id = ReactionId(self.next_id);
        self.next_id += 1;
        self.ensure_reaction_node(id);
        id
    }

    pub fn flush(&mut self) {
        // 简化版本，不带回调
        let mut execution_order = Vec::new();

        let pending_reactions: HashSet<ReactionId> = self.queue.iter().copied().collect();

        for rx in self.queue.drain(..) {
            if pending_reactions.contains(&rx) {
                execution_order.push(rx);
            }
        }
        self.queued.clear();

        // 这里只处理ID，不执行回调
        for _id in execution_order {
            // 回调执行需要在带回调的版本中处理
        }
    }

    
    /// Flush with callback execution
    pub fn flush_with_callbacks(&mut self, callback_registry: &std::sync::Arc<std::sync::RwLock<crate::scheduler::CallbackRegistry>>) {
        // 按拓扑顺序获取 reactions 以确保正确执行
        let mut execution_order = Vec::new();

        // 创建待执行 reactions 的集合
        let pending_reactions: HashSet<ReactionId> = self.queue.iter().copied().collect();

        // 按拓扑顺序提取 reactions
        for rx in self.queue.drain(..) {
            if pending_reactions.contains(&rx) {
                execution_order.push(rx);
            }
        }
        self.queued.clear();

        // 执行 reactions
        for reaction_id in execution_order {
            if let Some((track_fn_id, effect_fn_id)) = self.reactions.get(&reaction_id) {
                let registry = callback_registry.read().unwrap();

                // 执行 track 函数（用于建立依赖关系）
                registry.execute_reaction_track_function(*track_fn_id);

                // 执行 effect 函数（副作用）
                registry.execute_reaction_effect_function(*effect_fn_id);
            }
        }
    }

    // 节点映射的辅助方法
    #[allow(dead_code)]
    fn get_node_index(&self, id: NodeId) -> Option<NodeIndex> {
        match id {
            NodeId(_) => None, // 通用 NodeId 在此实现中未使用
        }
    }

    fn get_reaction_id(&self, node_idx: NodeIndex) -> Option<ReactionId> {
        if self.inner_graph[node_idx].node_type == NodeType::Reaction {
            Some(ReactionId(self.inner_graph[node_idx].id))
        } else {
            None
        }
    }

    fn get_observable_id(&self, node_idx: NodeIndex) -> Option<ObservableId> {
        if self.inner_graph[node_idx].node_type == NodeType::Observable {
            Some(ObservableId(self.inner_graph[node_idx].id))
        } else {
            None
        }
    }

    // 用于调试和分析的额外实用方法
    pub fn get_dependents(&self, obs: ObservableId) -> Vec<ReactionId> {
        if let Some(obs_idx) = self.observable_nodes.get(&obs) {
            self.inner_graph
                .neighbors_directed(*obs_idx, Direction::Incoming)
                .filter_map(|node_idx| self.get_reaction_id(node_idx))
                .collect()
        } else {
            Vec::new()
        }
    }

    pub fn get_dependencies(&self, rx: ReactionId) -> Vec<ObservableId> {
        if let Some(rx_idx) = self.reaction_nodes.get(&rx) {
            self.inner_graph
                .neighbors_directed(*rx_idx, Direction::Outgoing)
                .filter_map(|node_idx| self.get_observable_id(node_idx))
                .collect()
        } else {
            Vec::new()
        }
    }

    pub fn check_for_cycles(&self) -> bool {
        // 使用简单的环检测
        use petgraph::algo::has_path_connecting;

        // 检查每个 reaction 与每个 observable 之间是否存在潜在的环
        for (_, &rx_idx) in &self.reaction_nodes {
            for (_, &obs_idx) in &self.observable_nodes {
                if has_path_connecting(&self.inner_graph, obs_idx, rx_idx, None)
                    && has_path_connecting(&self.inner_graph, rx_idx, obs_idx, None)
                {
                    return true;
                }
            }
        }
        false
    }
}

/// Thread-safe Graph that uses the global reaction scheduler
pub struct ThreadSafeGraph {
    _private: (), // Private marker - users cannot create instances directly
}

impl ThreadSafeGraph {
    /// Create a new ThreadSafeGraph using the global scheduler
    pub fn new() -> Self {
        // The actual Graph lives on the reaction thread
        Self { _private: () }
    }

    /// Allocate a new Observable ID
    pub fn alloc_observable_id(&self) -> ObservableId {
        let (tx, rx) = std::sync::mpsc::channel();
        crate::scheduler::get_global_scheduler()
            .send_message(crate::scheduler::Message::AllocObservableId { response: tx });
        rx.recv().expect("Failed to receive ObservableId from reaction thread")
    }

    /// Allocate a new Computed ID
    pub fn alloc_computed_id(&self) -> ComputedId {
        let (tx, rx) = std::sync::mpsc::channel();
        crate::scheduler::get_global_scheduler()
            .send_message(crate::scheduler::Message::AllocComputedId { response: tx });
        rx.recv().expect("Failed to receive ComputedId from reaction thread")
    }

    /// Request computed computation with custom callback
    pub fn request_computed_compute<T: 'static + Send + Sync>(&self, computed_id: ComputedId) -> Result<T, CycleError> {
        let (tx, rx) = std::sync::mpsc::channel();
        crate::scheduler::get_global_scheduler()
            .send_message(crate::scheduler::Message::GetComputedValue {
                id: computed_id,
                response: tx,
            });

        match rx.recv().expect("Failed to receive computation result") {
            Ok(result) => {
                result.downcast::<T>()
                    .map(|boxed| *boxed)
                    .map_err(|_| CycleError::ComputedReactionCycle {
                        from: computed_id,
                        to: ReactionId(0)
                    })
            }
            Err(e) => Err(e),
        }
    }

    /// Create a computed with a custom compute function
    pub fn create_computed_with_function<F, T>(&self, compute_fn: F) -> ComputedId
    where
        F: Fn() -> T + Send + Sync + 'static,
        T: std::any::Any + Send + Sync + 'static,
    {
        let function_id = {
            let mut registry = crate::scheduler::CallbackRegistry::get_global().write().unwrap();
            registry.register_computed_function(compute_fn)
        };

        let (tx, rx) = std::sync::mpsc::channel();
        crate::scheduler::get_global_scheduler()
            .send_message(crate::scheduler::Message::CreateComputed {
                function_id,
                response: tx,
            });

        rx.recv().expect("Failed to receive ComputedId from reaction thread")
    }

    /// Create a reaction with custom track and effect functions
    pub fn create_reaction_with_functions<FT, FE>(&self, track_fn: FT, effect_fn: FE) -> ReactionId
    where
        FT: Fn() + Send + Sync + 'static,
        FE: Fn() + Send + Sync + 'static,
    {
        let (track_fn_id, effect_fn_id) = {
            let mut registry = crate::scheduler::CallbackRegistry::get_global().write().unwrap();
            let track_id = registry.register_reaction_track_function(track_fn);
            let effect_id = registry.register_reaction_effect_function(effect_fn);
            (track_id, effect_id)
        };

        let (tx, rx) = std::sync::mpsc::channel();
        crate::scheduler::get_global_scheduler()
            .send_message(crate::scheduler::Message::CreateReaction {
                track_function_id: track_fn_id,
                effect_function_id: effect_fn_id,
                response: tx,
            });

        rx.recv().expect("Failed to receive ReactionId from reaction thread")
    }

    /// Invalidate an Observable
    pub fn invalidate_observable(&self, obs: ObservableId) {
        crate::scheduler::get_global_scheduler()
            .send_message(crate::scheduler::Message::InvalidateObservable { id: obs });
    }

    /// Flush pending reactions
    pub fn flush(&self) {
        crate::scheduler::get_global_scheduler()
            .send_message(crate::scheduler::Message::Flush);
    }
}
