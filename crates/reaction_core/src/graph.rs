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
    pub(crate) reactions: HashMap<ReactionId, (Box<dyn FnMut(&mut Graph<S>)>, Box<dyn FnMut()>)>,
    pub(crate) computed_fns: HashMap<ComputedId, Box<dyn FnMut(&mut Graph<S>)>>,

    // compute_start/compute_end 模式
    next_compute_id: u64,
    current_compute_id: Option<u64>,
    compute_dependencies: HashMap<u64, Vec<ObservableId>>,

    // 计算回调机制
    compute_callback: Option<Box<dyn FnMut(ComputedId) -> Box<dyn std::any::Any>>>,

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
            compute_callback: None,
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

    // 计算回调机制
    pub fn set_compute_callback<F>(&mut self, callback: F)
    where
        F: FnMut(ComputedId) -> Box<dyn std::any::Any> + 'static,
    {
        self.compute_callback = Some(Box::new(callback));
    }

    pub fn request_computed_compute<T>(&mut self, computed_id: ComputedId) -> Result<T, CycleError>
    where
        T: 'static,
    {
        if let Some(ref mut callback) = self.compute_callback {
            let result = callback(computed_id);

            // 尝试将结果转换为类型 T
            result.downcast::<T>()
                .map(|boxed| *boxed)
                .map_err(|_| CycleError::ComputedReactionCycle {
                    from: computed_id,
                    to: ReactionId(0)
                })
        } else {
            Err(CycleError::ComputedReactionCycle {
                from: computed_id,
                to: ReactionId(0)
            })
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

    pub fn create_computed<F>(&mut self, compute_fn: F) -> ComputedId
    where
        F: FnMut(&mut Graph<S>) + 'static,
    {
        let id = ComputedId(self.next_id);
        self.next_id += 1;

        // 确保 petgraph 中存在节点
        let node_idx = self.inner_graph.add_node(NodeData {
            node_type: NodeType::Computed,
            id: id.0,
        });
        self.computed_nodes.insert(id, node_idx);

        // 存储计算函数
        self.computed_fns.insert(id, Box::new(compute_fn));

        // 立即跟踪依赖关系
        self.retrack_computed(id);

        id
    }

    pub fn retrack_computed(&mut self, id: ComputedId) {
        if let Some(mut compute_fn) = self.computed_fns.remove(&id) {
            self.track_computed_start(id);
            (compute_fn)(self);
            self.track_computed_end();
            self.computed_fns.insert(id, compute_fn);
        }
    }

    pub fn compute_value<T, F>(&mut self, cx: ComputedId, compute_fn: F) -> Result<T, CycleError>
    where
        F: FnOnce(&mut Graph<S>) -> T,
    {
        // 开始跟踪依赖
        self.track_computed_start(cx);

        // 执行计算函数
        let result = compute_fn(self);

        // 结束跟踪
        self.track_computed_end();

        Ok(result)
    }

    pub fn create_reaction<FT, FE>(&mut self, track: FT, effect: FE) -> ReactionId
    where
        FT: FnMut(&mut Graph<S>) + 'static,
        FE: FnMut() + 'static,
    {
        let id = ReactionId(self.next_id);
        self.next_id += 1;

        // 确保 petgraph 中存在节点
        self.ensure_reaction_node(id);

        self.reactions
            .insert(id, (Box::new(track), Box::new(effect)));
        self.retrack(id);
        id
    }

    pub fn retrack(&mut self, id: ReactionId) {
        if let Some((mut track, effect)) = self.reactions.remove(&id) {
            self.track_start(id);
            (track)(self);
            self.track_end();
            self.reactions.insert(id, (track, effect));
        }
    }

    pub fn run_effect(&mut self, id: ReactionId) {
        if let Some((track, mut effect)) = self.reactions.remove(&id) {
            (effect)();
            self.reactions.insert(id, (track, effect));
        }
    }

    pub fn flush(&mut self) {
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
        for id in execution_order {
            self.retrack(id);
            self.run_effect(id);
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
