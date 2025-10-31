//! 等价性比较策略
//!
//! 为跨平台响应式状态管理提供通用的等价性比较抽象
//! 支持在 JS/WASM、Swift、Kotlin、Dart 等平台上实现

/// 等价性比较策略标识符
///
/// 这些策略将在不同平台上以相应的方式实现：
/// - JS: === (reference), Object.is (shallow), custom functions
/// - Swift: === (reference), == (shallow), custom closures
/// - Kotlin: === (reference), == (shallow), custom lambdas
/// - Dart: identical (reference), == (shallow), custom functions
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EqualityStrategy {
    /// 引用相等策略
    ///
    /// 比较引用/指针是否相同，不比较内容
    /// 适用于对象引用、数组、Map 等复合类型
    Reference,

    /// 浅层比较策略
    ///
    /// 比较值的直接内容，不深度递归
    /// 适用于原始类型和简单的结构比较
    Shallow,

    /// 自定义策略
    ///
    /// 由用户提供的比较函数实现
    /// 在 Rust 中用函数指针，在其他平台用相应机制
    Custom(u64), // 存储自定义比较函数的 ID
}

impl Default for EqualityStrategy {
    fn default() -> Self {
        EqualityStrategy::Shallow // 默认使用浅层比较
    }
}

impl EqualityStrategy {
    /// 获取策略的标识符，用于跨平台序列化
    pub fn id(&self) -> u32 {
        match self {
            EqualityStrategy::Reference => 1,
            EqualityStrategy::Shallow => 2,
            EqualityStrategy::Custom(id) => 0x80000000 | (*id as u32 & 0x7FFFFFFF),
        }
    }

    /// 从标识符创建策略
    pub fn from_id(id: u32) -> Option<Self> {
        match id {
            1 => Some(EqualityStrategy::Reference),
            2 => Some(EqualityStrategy::Shallow),
            id if id & 0x80000000 != 0 => {
                Some(EqualityStrategy::Custom((id & 0x7FFFFFFF) as u64))
            }
            _ => None,
        }
    }

    /// 检查是否为内置策略
    pub fn is_builtin(&self) -> bool {
        matches!(self, EqualityStrategy::Reference | EqualityStrategy::Shallow)
    }
}

/// 等价性比较结果
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EqualityResult {
    /// 值相等，不需要更新
    Equal,
    /// 值不相等，需要更新
    NotEqual,
    /// 无法确定（例如自定义比较函数返回错误）
    Unknown,
}

/// 等价性比较器接口
///
/// 这是一个通用接口，不同平台需要实现相应版本
pub trait EqualityComparator<T> {
    /// 比较两个值是否等价
    fn compare(&self, old: &T, new: &T) -> EqualityResult;

    /// 获取策略类型
    fn strategy(&self) -> EqualityStrategy;
}

/// Rust 平台的内置比较器实现

/// 引用相等比较器（Rust 版本）
///
/// 注意：在 Rust 中真正的引用相等比较比较复杂，
/// 这里提供简化实现，主要用于跨平台一致性
#[derive(Debug)]
pub struct ReferenceComparator;

impl<T> EqualityComparator<T> for ReferenceComparator {
    fn compare(&self, _old: &T, _new: &T) -> EqualityResult {
        // 在 Rust 中，我们无法直接进行引用相等比较
        // 这个比较器主要用于跨平台接口一致性
        // 实际使用中，建议使用 ShallowComparator 或自定义比较器
        EqualityResult::NotEqual
    }

    fn strategy(&self) -> EqualityStrategy {
        EqualityStrategy::Reference
    }
}

/// 浅层比较器（Rust 版本）
#[derive(Debug)]
pub struct ShallowComparator;

impl<T: PartialEq> EqualityComparator<T> for ShallowComparator {
    fn compare(&self, old: &T, new: &T) -> EqualityResult {
        if old == new {
            EqualityResult::Equal
        } else {
            EqualityResult::NotEqual
        }
    }

    fn strategy(&self) -> EqualityStrategy {
        EqualityStrategy::Shallow
    }
}

/// 自定义比较器
pub struct CustomComparator<T> {
    compare_fn: Box<dyn Fn(&T, &T) -> EqualityResult>,
    id: u64,
}

impl<T> std::fmt::Debug for CustomComparator<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CustomComparator")
            .field("compare_fn", &"<custom function>")
            .field("id", &self.id)
            .finish()
    }
}

impl<T> CustomComparator<T> {
    /// 创建新的自定义比较器
    pub fn new<F>(compare_fn: F) -> Self
    where
        F: Fn(&T, &T) -> EqualityResult + 'static
    {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);

        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        Self {
            compare_fn: Box::new(compare_fn),
            id,
        }
    }
}

impl<T> EqualityComparator<T> for CustomComparator<T> {
    fn compare(&self, old: &T, new: &T) -> EqualityResult {
        (self.compare_fn)(old, new)
    }

    fn strategy(&self) -> EqualityStrategy {
        EqualityStrategy::Custom(self.id)
    }
}

/// 便捷的比较函数

/// 创建引用相等比较器
pub fn reference_comparator<T>() -> impl EqualityComparator<T> {
    ReferenceComparator
}

/// 创建浅层比较器
pub fn shallow_comparator<T: PartialEq>() -> impl EqualityComparator<T> {
    ShallowComparator
}

/// 创建自定义比较器
pub fn custom_comparator<T, F>(compare_fn: F) -> impl EqualityComparator<T>
where
    F: Fn(&T, &T) -> EqualityResult + 'static,
{
    CustomComparator::new(compare_fn)
}

/// 常用的比较函数（用于自定义比较器）
pub mod utils {
    use super::*;

    /// 总是认为值不同（强制更新）
    pub fn always_different<T>(_old: &T, _new: &T) -> EqualityResult {
        EqualityResult::NotEqual
    }

    /// 总是认为值相同（永不更新）
    pub fn always_same<T>(_old: &T, _new: &T) -> EqualityResult {
        EqualityResult::Equal
    }

    /// 浮点数模糊比较
    pub fn fuzzy_float_equal(old: f64, new: f64, epsilon: Option<f64>) -> EqualityResult {
        let eps = epsilon.unwrap_or(f64::EPSILON);
        if (old - new).abs() < eps {
            EqualityResult::Equal
        } else {
            EqualityResult::NotEqual
        }
    }

    /// 字符串忽略大小写比较
    pub fn case_insensitive_string_equal(old: &str, new: &str) -> EqualityResult {
        if old.eq_ignore_ascii_case(new) {
            EqualityResult::Equal
        } else {
            EqualityResult::NotEqual
        }
    }

    /// 集合只比较长度
    pub fn length_equal<T>(old: &[T], new: &[T]) -> EqualityResult {
        if old.len() == new.len() {
            EqualityResult::Equal
        } else {
            EqualityResult::NotEqual
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use utils::*;

    #[test]
    fn test_equality_strategy() {
        assert_eq!(EqualityStrategy::Reference.id(), 1);
        assert_eq!(EqualityStrategy::Shallow.id(), 2);

        let custom = EqualityStrategy::Custom(123);
        assert!(custom.id() & 0x80000000 != 0);

        assert_eq!(EqualityStrategy::from_id(1), Some(EqualityStrategy::Reference));
        assert_eq!(EqualityStrategy::from_id(2), Some(EqualityStrategy::Shallow));
        assert!(EqualityStrategy::Reference.is_builtin());
        assert!(EqualityStrategy::Shallow.is_builtin());
        assert!(!custom.is_builtin());
    }

    #[test]
    fn test_shallow_comparator() {
        let comp = shallow_comparator::<i32>();
        assert_eq!(comp.strategy(), EqualityStrategy::Shallow);
        assert_eq!(comp.compare(&5, &5), EqualityResult::Equal);
        assert_eq!(comp.compare(&5, &10), EqualityResult::NotEqual);
    }

    #[test]
    fn test_custom_comparator() {
        let comp = custom_comparator(always_different::<i32>);
        assert_eq!(comp.strategy(), EqualityStrategy::Custom(1)); // ID 从 1 开始
        assert_eq!(comp.compare(&5, &5), EqualityResult::NotEqual);

        let comp2 = custom_comparator(always_same::<i32>);
        assert_eq!(comp2.strategy(), EqualityStrategy::Custom(2));
        assert_eq!(comp2.compare(&5, &10), EqualityResult::Equal);
    }

    #[test]
    fn test_util_functions() {
        assert_eq!(fuzzy_float_equal(1.0, 1.0000000000000001, None), EqualityResult::Equal);
        assert_eq!(case_insensitive_string_equal("Hello", "hello"), EqualityResult::Equal);
        assert_eq!(length_equal(&[1, 2, 3], &[4, 5, 6]), EqualityResult::Equal);
        assert_eq!(length_equal(&[1, 2], &[3, 4, 5]), EqualityResult::NotEqual);
    }
}