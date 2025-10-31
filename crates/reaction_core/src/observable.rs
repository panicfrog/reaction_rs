use crate::graph::{Graph, ObservableId, CycleError};
use crate::scheduler::Scheduler;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Debug)]
pub struct Observable<T> {
    id: Option<ObservableId>,
    value: Rc<RefCell<T>>,
}

impl<T> Clone for Observable<T> {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            value: self.value.clone(),
        }
    }
}

impl<T> Observable<T> {
    /// 创建新的 Observable 实例
    pub fn new(value: T) -> Self {
        Self {
            id: None,
            value: Rc::new(RefCell::new(value))
        }
    }

    /// 在图中注册此 Observable，获取唯一 ID
    pub fn register<S: Scheduler + 'static>(&mut self, graph: &mut Graph<S>) {
        if self.id.is_none() {
            self.id = Some(graph.alloc_observable_id());
        }
    }

    /// 获取值的克隆，同时记录依赖关系
    ///
    /// 这是最安全的方式，避免借用冲突
    pub fn get_cloned<S: Scheduler + 'static>(&self, graph: &mut Graph<S>) -> Result<T, CycleError>
    where T: Clone
    {
        if let Some(id) = self.id {
            graph.record_edge(id)?;
        }
        Ok(self.value.borrow().clone())
    }

    /// 使用回调函数访问值
    ///
    /// 提供安全的访问方式，避免借用冲突
    pub fn with_value<S, F, R>(&self, graph: &mut Graph<S>, f: F) -> Result<R, CycleError>
    where
        S: Scheduler + 'static,
        F: FnOnce(&T) -> R,
    {
        if let Some(id) = self.id {
            graph.record_edge(id)?;
        }
        Ok(f(&self.value.borrow()))
    }

    /// 获取值的引用（保持向后兼容）
    ///
    /// ⚠️ 注意：此方法可能导致借用冲突，推荐使用 `get_cloned()` 或 `with_value()`
    pub fn get<S: Scheduler + 'static>(&self, graph: &mut Graph<S>) -> Result<std::cell::Ref<'_, T>, CycleError> {
        if let Some(id) = self.id {
            graph.record_edge(id)?;
        }
        Ok(self.value.borrow())
    }

    /// 在 compute_start/compute_end 模式下获取值，并记录依赖关系
    ///
    /// 这是跨语言友好的方法，通过 compute_id 来记录依赖
    pub fn get_with_deps<S: Scheduler + 'static>(&self, graph: &mut Graph<S>, compute_id: u64) -> Result<T, CycleError>
    where
        T: Clone,
    {
        if let Some(id) = self.id {
            graph.record_edge_for_compute(compute_id, id)?;
        }
        Ok(self.value.borrow().clone())
    }
}

impl<T: PartialEq> Observable<T> {
    /// 设置新值，如果值发生变化则触发失效传播
    pub fn set<S: Scheduler + 'static>(&self, graph: &mut Graph<S>, value: T) -> bool {
        let mut current = self.value.borrow_mut();
        if *current != value {
            *current = value;
            drop(current); // 释放借用
            if let Some(id) = self.id {
                graph.invalidate_observable(id);
            }
            true
        } else {
            false
        }
    }

    /// 尝试设置新值，但只在值不同时才设置
    pub fn try_set<S: Scheduler + 'static>(&self, graph: &mut Graph<S>, value: T) -> Result<bool, CycleError> {
        let mut current = self.value.borrow_mut();
        if *current != value {
            *current = value;
            drop(current); // 释放借用
            if let Some(id) = self.id {
                graph.invalidate_observable(id);
            }
            Ok(true)
        } else {
            Ok(false)
        }
    }
}
