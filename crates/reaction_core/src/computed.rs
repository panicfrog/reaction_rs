use crate::graph::{Graph, CycleError, ComputedId, ReactionId};
use crate::scheduler::Scheduler;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Debug)]
pub struct Computed<T> {
    inner: Rc<ComputedInner<T>>,
}

struct ComputedInner<T> {
    id: ComputedId,
    value: RefCell<Option<T>>,
    dirty: Cell<bool>,
    version: Cell<u64>,
}

impl<T> std::fmt::Debug for ComputedInner<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ComputedInner")
            .field("id", &self.id)
            .field("value", &"<computed_value>")
            .field("dirty", &self.dirty)
            .field("version", &self.version)
            .finish()
    }
}

impl<T> Computed<T> {
    /// 创建新的 Computed 实例，需要提供 computed_id
    /// 计算逻辑由外部端通过 computed_id 管理
    pub fn new(computed_id: ComputedId) -> Self {
        Self {
            inner: Rc::new(ComputedInner {
                id: computed_id,
                value: RefCell::new(None),
                dirty: Cell::new(true),
                version: Cell::new(0),
            }),
        }
    }

    /// 获取 Computed 的 ID
    pub fn id(&self) -> ComputedId {
        self.inner.id
    }

    /// 获取计算值的克隆，如果需要则重新计算
    ///
    /// 这是最安全的访问方式，返回值的克隆而不是引用
    pub fn get_cloned<S: Scheduler + 'static>(&self, graph: &mut Graph<S>) -> Result<T, CycleError>
    where
        T: Clone + 'static,
    {
        if self.inner.dirty.get() || self.inner.value.borrow().is_none() {
            // 向外部端请求计算值
            let new_value = graph.request_computed_compute(self.inner.id)?;
            *self.inner.value.borrow_mut() = Some(new_value);
            self.inner.dirty.set(false);
        }

        let value_ref = self.inner.value.borrow();
        match value_ref.as_ref() {
            Some(value) => Ok(value.clone()),
            None => {
                Err(CycleError::ComputedReactionCycle {
                    from: self.inner.id,
                    to: ReactionId(0)   // placeholder
                })
            }
        }
    }

    /// 在 compute_start/compute_end 模式下获取值，并记录依赖关系
    ///
    /// 这是跨语言友好的方法，通过 compute_id 来记录依赖
    pub fn get_with_deps<S: Scheduler + 'static>(&self, graph: &mut Graph<S>, compute_id: u64) -> Result<T, CycleError>
    where
        T: Clone + 'static,
    {
        // 记录这个 computed 被访问了
        graph.record_computed_access_for_compute(compute_id)?;

        // 如果需要计算或值为空，请求外部端计算
        if self.inner.dirty.get() || self.inner.value.borrow().is_none() {
            let new_value = graph.request_computed_compute(self.inner.id)?;
            *self.inner.value.borrow_mut() = Some(new_value);
            self.inner.dirty.set(false);
        }

        let value_ref = self.inner.value.borrow();
        match value_ref.as_ref() {
            Some(value) => Ok(value.clone()),
            None => {
                Err(CycleError::ComputedReactionCycle {
                    from: self.inner.id,
                    to: ReactionId(0)   // placeholder
                })
            }
        }
    }

    /// 使用回调函数访问计算值
    ///
    /// 提供安全的访问方式，在回调函数中处理值的引用
    pub fn access<F, R>(&self, f: F) -> Option<R>
    where
        F: FnOnce(&T) -> R,
    {
        let value_ref = self.inner.value.borrow();
        value_ref.as_ref().map(f)
    }

    /// 标记为脏值，下次访问时需要重新计算
    pub fn invalidate(&self) {
        self.inner.dirty.set(true);
        self.inner.version.set(self.inner.version.get() + 1);
    }

    /// 获取当前版本号
    pub fn version(&self) -> u64 {
        self.inner.version.get()
    }

    /// 检查是否为脏值
    pub fn is_dirty(&self) -> bool {
        self.inner.dirty.get()
    }
}

// 为了支持等价性比较策略，为实现了 PartialEq 的类型添加方法
impl<T: PartialEq> Computed<T> {
    /// 比较新旧值是否相等（用于优化）
    pub fn equals(&self, other: &T) -> bool {
        self.inner.value.borrow().as_ref().map_or(false, |v| v == other)
    }

    /// 内部设置方法（仅用于计算系统内部，外部不应该调用）
    /// ⚠️  这是一个私有方法，外部代码不应该使用
    pub(crate) fn set_internal(&self, value: T) -> bool {
        let mut current = self.inner.value.borrow_mut();
        let changed = current.as_ref() != Some(&value);
        if changed {
            *current = Some(value);
            self.inner.dirty.set(false);
            self.inner.version.set(self.inner.version.get() + 1);
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::observable::Observable;
    use crate::scheduler::ImmediateScheduler;

    #[test]
    fn test_computed_basic() {
        let computed_id = ComputedId(1);
        let computed = Computed::<i32>::new(computed_id);
        assert_eq!(computed.id(), computed_id);
        assert_eq!(computed.version(), 0);
        assert!(computed.is_dirty());
    }

    #[test]
    fn test_computed_get_cloned() {
        let computed_id = ComputedId(1);
        let computed = Computed::<i32>::new(computed_id);
        let mut graph = Graph::new(ImmediateScheduler);

        // 设置计算回调
        graph.set_compute_callback(move |id| {
            if id == computed_id {
                Box::new(42i32)
            } else {
                panic!("Unexpected computed ID: {:?}", id);
            }
        });

        let result1 = computed.get_cloned(&mut graph).unwrap();
        let result2 = computed.get_cloned(&mut graph).unwrap();

        assert_eq!(result1, 42);
        assert_eq!(result2, 42);
        assert!(!computed.is_dirty());
    }

    #[test]
    fn test_computed_get_with_deps() {
        let computed_id = ComputedId(1);
        let computed = Computed::<i32>::new(computed_id);
        let mut graph = Graph::new(ImmediateScheduler);

        // 设置计算回调
        graph.set_compute_callback(move |id| {
            if id == computed_id {
                Box::new(42i32)
            } else {
                panic!("Unexpected computed ID: {:?}", id);
            }
        });

        let compute_id = graph.compute_start();
        let result = computed.get_with_deps(&mut graph, compute_id).unwrap();
        graph.compute_end(compute_id);

        assert_eq!(result, 42);
        assert!(!computed.is_dirty());
    }

    #[test]
    fn test_computed_access() {
        let computed_id = ComputedId(1);
        let computed = Computed::<i32>::new(computed_id);
        let mut graph = Graph::new(ImmediateScheduler);

        // 先通过回调设置值
        graph.set_compute_callback(move |id| {
            if id == computed_id {
                Box::new(42i32)
            } else {
                panic!("Unexpected computed ID: {:?}", id);
            }
        });

        // 触发计算
        let _ = computed.get_cloned(&mut graph);

        let result = computed.access(|value| {
            *value * 2
        }).unwrap();

        assert_eq!(result, 84);
    }

    #[test]
    fn test_computed_invalidation() {
        let computed_id = ComputedId(1);
        let computed = Computed::<i32>::new(computed_id);
        let mut graph = Graph::new(ImmediateScheduler);

        // 设置计算回调
        graph.set_compute_callback(move |id| {
            if id == computed_id {
                Box::new(42i32)
            } else {
                panic!("Unexpected computed ID: {:?}", id);
            }
        });

        // 先计算一次
        let _ = computed.get_cloned(&mut graph);
        assert!(!computed.is_dirty());

        computed.invalidate();

        assert!(computed.is_dirty());
        assert_eq!(computed.version(), 1);
    }

    #[test]
    fn test_computed_equality() {
        let computed_id = ComputedId(1);
        let computed = Computed::<i32>::new(computed_id);
        let mut graph = Graph::new(ImmediateScheduler);

        // 设置计算回调
        graph.set_compute_callback(move |id| {
            if id == computed_id {
                Box::new(42i32)
            } else {
                panic!("Unexpected computed ID: {:?}", id);
            }
        });

        // 先计算一次
        let _ = computed.get_cloned(&mut graph);

        assert!(computed.equals(&42));
        assert!(!computed.equals(&24));
    }

    #[test]
    fn test_computed_dependency_tracking() {
        let mut graph = Graph::new(ImmediateScheduler);
        let mut obs = Observable::new(10);
        obs.register(&mut graph);

        let computed_id = ComputedId(1);
        let computed = Computed::<i32>::new(computed_id);

        // 设置计算回调，模拟依赖追踪
        graph.set_compute_callback(move |id| {
            if id == computed_id {
                // 在真实场景中，这里会触发 compute_start/compute_end
                // 并调用 obs.get_with_deps()
                Box::new(20i32) // obs_val * 2 = 10 * 2
            } else {
                panic!("Unexpected computed ID: {:?}", id);
            }
        });

        // 验证计算结果
        let final_val = computed.get_cloned(&mut graph).unwrap();
        assert_eq!(final_val, 20);
    }

    #[test]
    fn test_computed_chain() {
        let mut graph = Graph::new(ImmediateScheduler);

        let computed1_id = ComputedId(1);
        let computed2_id = ComputedId(2);
        let computed1 = Computed::<i32>::new(computed1_id);
        let computed2 = Computed::<i32>::new(computed2_id);

        // 设置计算回调
        graph.set_compute_callback(move |id| {
            if id == computed1_id {
                Box::new(6i32)  // base_val * 2 = 3 * 2
            } else if id == computed2_id {
                Box::new(16i32) // val1 + 10 = 6 + 10
            } else {
                panic!("Unexpected computed ID: {:?}", id);
            }
        });

        assert_eq!(computed1.get_cloned(&mut graph).unwrap(), 6);
        assert_eq!(computed2.get_cloned(&mut graph).unwrap(), 16);
    }

    #[test]
    fn test_computed_callback_integration() {
        let mut graph = Graph::new(ImmediateScheduler);

        let computed1_id = ComputedId(1);
        let computed2_id = ComputedId(2);
        let computed1 = Computed::<i32>::new(computed1_id);
        let computed2 = Computed::<String>::new(computed2_id);

        // 设置计算回调，支持多种类型
        graph.set_compute_callback(move |id| {
            if id == computed1_id {
                Box::new(42i32)
            } else if id == computed2_id {
                Box::new("hello".to_string())
            } else {
                panic!("Unexpected computed ID: {:?}", id);
            }
        });

        let result1 = computed1.get_cloned(&mut graph).unwrap();
        let result2 = computed2.get_cloned(&mut graph).unwrap();

        assert_eq!(result1, 42);
        assert_eq!(result2, "hello");
    }
}
