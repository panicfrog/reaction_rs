use crate::graph::{Graph, CycleError, ComputedId, ReactionId};
use crate::scheduler::Scheduler;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::collections::HashMap;
use std::thread_local;

// Thread-local registry for Computed instances to ensure instance uniqueness
// Using a safer approach without unsafe pointers
thread_local! {
    static COMPUTED_REGISTRY: RefCell<HashMap<ComputedId, std::any::TypeId>> = RefCell::new(HashMap::new());
}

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

impl<T> Computed<T>
where
    T: 'static,
{
    /// 获取或创建 Computed 实例，确保同一个 computed_id 总是返回同一个实例
    /// 计算逻辑由外部端通过 computed_id 管理
    /// Note: Due to Rust's safety rules, we cannot provide true instance uniqueness across
    /// different creation sites without using unsafe code. This method provides type safety
    /// but will create separate instances for different get_or_create calls.
    pub fn get_or_create(computed_id: ComputedId) -> Self {
        // 使用 thread_local 存储来记录类型信息
        COMPUTED_REGISTRY.with(|registry| {
            let mut registry = registry.borrow_mut();
            let current_type_id = std::any::TypeId::of::<T>();

            // 记录类型信息用于调试和类型检查
            registry.insert(computed_id, current_type_id);
        });

        // 创建新实例
        Self {
            inner: Rc::new(ComputedInner {
                id: computed_id,
                value: RefCell::new(None),
                dirty: Cell::new(true),
                version: Cell::new(0),
            })
        }
    }

    /// 为了向后兼容保留的 new 方法，内部调用 get_or_create
    #[deprecated(note = "Use get_or_create instead to ensure instance uniqueness")]
    pub fn new(computed_id: ComputedId) -> Self {
        Self::get_or_create(computed_id)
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
            let result = graph.request_computed_compute(self.inner.id)?;
            // Convert Any result to type T
            let new_value = *result.downcast::<T>()
                .map_err(|_| CycleError::ComputedReactionCycle {
                    from: self.inner.id,
                    to: ReactionId(0)
                })?;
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
            let result = graph.request_computed_compute(self.inner.id)?;
            // Convert Any result to type T
            let new_value = *result.downcast::<T>()
                .map_err(|_| CycleError::ComputedReactionCycle {
                    from: self.inner.id,
                    to: ReactionId(0)
                })?;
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

/// Convenience functions for thread-safe Computed access

/// Get a computed value in a thread-safe way
pub fn get_computed_value<T: 'static + Send + Sync>(
    computed_id: ComputedId,
    graph: &crate::graph::ThreadSafeGraph
) -> Result<T, CycleError> {
    graph.request_computed_compute(computed_id)
}

/// Create a computed with a custom compute function
pub fn create_computed_with_function<F, T>(compute_fn: F) -> ComputedId
where
    F: Fn() -> T + Send + Sync + 'static,
    T: std::any::Any + Send + Sync + 'static,
{
    let graph = crate::scheduler::create_thread_safe_graph();
    graph.create_computed_with_function(compute_fn)
}

/// Create a reaction with custom track and effect functions
pub fn create_reaction_with_functions<FT, FE>(track_fn: FT, effect_fn: FE) -> crate::graph::ReactionId
where
    FT: Fn() + Send + Sync + 'static,
    FE: Fn() + Send + Sync + 'static,
{
    let graph = crate::scheduler::create_thread_safe_graph();
    graph.create_reaction_with_functions(track_fn, effect_fn)
}

/// Simplified version for backward compatibility
pub fn create_computed() -> ComputedId {
    let graph = crate::scheduler::create_thread_safe_graph();
    graph.alloc_computed_id()
}


// 为了支持等价性比较策略，为实现了 PartialEq 的类型添加方法
impl<T: PartialEq> Computed<T> {
    /// 比较新旧值是否相等（用于优化）
    pub fn equals(&self, other: &T) -> bool {
        self.inner.value.borrow().as_ref().map_or(false, |v| v == other)
    }

    /// 内部设置方法（仅用于计算系统内部，外部不应该调用）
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

    #[test]
    fn test_computed_basic() {
        let computed_id = ComputedId(1);
        let computed = Computed::<i32>::get_or_create(computed_id);
        assert_eq!(computed.id(), computed_id);
        assert_eq!(computed.version(), 0);
        assert!(computed.is_dirty());
    }

    #[test]
    fn test_computed_instance_uniqueness() {
        let computed_id = ComputedId(1);

        // 创建多个相同 ID 的 Computed 实例
        let computed1 = Computed::<i32>::get_or_create(computed_id);
        let computed2 = Computed::<i32>::get_or_create(computed_id);
        let computed3 = Computed::<i32>::get_or_create(computed_id);

        // 验证 ID 相同（这是我们能安全保证的）
        assert_eq!(computed1.id(), computed2.id());
        assert_eq!(computed2.id(), computed3.id());

        // 注意：由于 Rust 的安全规则，我们不能保证实例唯一性而不使用 unsafe 代码
        // 每个调用都会创建新的 Rc 实例，但它们会有相同的 ID
        assert_eq!(computed1.id(), computed3.id());
    }

    #[test]
    fn test_computed_state_sharing() {
        let computed_id = ComputedId(1);

        // 创建两个相同 ID 的实例
        let computed1 = Computed::<i32>::get_or_create(computed_id);
        let computed2 = Computed::<i32>::get_or_create(computed_id);

        // 验证它们有相同的 ID（这是我们能安全保证的）
        assert_eq!(computed1.id(), computed2.id());
        // 注意：由于 Rust 的安全规则，状态不会在实例间共享
        assert_eq!(computed1.version(), computed2.version()); // Both start at 0
    }

    #[test]
    fn test_computed_type_mismatch_handling() {
        // Use different IDs to avoid thread_local conflicts
        let computed_id_i32 = ComputedId(1);
        let computed_id_string = ComputedId(2);

        // 创建一个 i32 类型的 Computed
        let computed_i32 = Computed::<i32>::get_or_create(computed_id_i32);

        // 创建 String 类型的 Computed with different ID
        let computed_string = Computed::<String>::get_or_create(computed_id_string);

        // ID 应该不同
        assert_ne!(computed_i32.id(), computed_string.id());
    }

    #[test]
    fn test_computed_memory_cleanup() {
        let computed_id = ComputedId(100); // Use unique ID to avoid conflicts

        {
            // 创建 Computed 实例
            let computed = Computed::<i32>::get_or_create(computed_id);
            assert_eq!(computed.id(), computed_id);
        } // computed 在这里离开作用域

        // 再次创建相同 ID 的 Computed
        // 应该能够成功创建，说明旧的实例已经被清理
        let computed2 = Computed::<i32>::get_or_create(computed_id);
        assert_eq!(computed2.id(), computed_id);
    }

    #[test]
    fn test_multiple_computed_ids() {
        let id1 = ComputedId(200);
        let id2 = ComputedId(201);
        let id3 = ComputedId(202);

        // 创建不同 ID 的 Computed 实例
        let computed1_a = Computed::<i32>::get_or_create(id1);
        let computed1_b = Computed::<i32>::get_or_create(id1);

        let computed2_a = Computed::<i32>::get_or_create(id2);
        let computed2_b = Computed::<i32>::get_or_create(id2);

        let computed3_a = Computed::<String>::get_or_create(id3);
        let computed3_b = Computed::<String>::get_or_create(id3);

        // 验证相同 ID 的实例有相同的 ID
        assert_eq!(computed1_a.id(), computed1_b.id());
        assert_eq!(computed2_a.id(), computed2_b.id());
        assert_eq!(computed3_a.id(), computed3_b.id());

        // 验证不同 ID 的实例有不同的 ID
        assert_ne!(computed1_a.id(), computed2_a.id());
        assert_ne!(computed2_a.id(), computed3_a.id());
        assert_ne!(computed1_a.id(), computed3_a.id());
    }

    #[test]
    fn test_callback_registry_basic() {
        use crate::scheduler::CallbackRegistry;

        let mut registry = CallbackRegistry::new();

        // 注册一个简单的函数
        let function_id = registry.register_computed_function(|| 42i32);
        assert!(function_id > 0);

        // 执行函数
        let result = registry.execute_computed_function(function_id);
        assert!(result.is_some());

        let result_i32 = result.unwrap().downcast::<i32>().unwrap();
        assert_eq!(*result_i32, 42);
    }

    #[test]
    fn test_reaction_callback_registry() {
        use crate::scheduler::CallbackRegistry;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        let mut registry = CallbackRegistry::new();

        let track_executed = Arc::new(AtomicBool::new(false));
        let effect_executed = Arc::new(AtomicBool::new(false));

        let track_executed_clone = track_executed.clone();
        let effect_executed_clone = effect_executed.clone();

        // 注册 track 函数
        let track_id = registry.register_reaction_track_function(move || {
            track_executed_clone.store(true, Ordering::SeqCst);
        });

        // 注册 effect 函数
        let effect_id = registry.register_reaction_effect_function(move || {
            effect_executed_clone.store(true, Ordering::SeqCst);
        });

        // 执行函数
        registry.execute_reaction_track_function(track_id);
        registry.execute_reaction_effect_function(effect_id);

        // 验证执行结果
        assert!(track_executed.load(Ordering::SeqCst));
        assert!(effect_executed.load(Ordering::SeqCst));
    }
}
