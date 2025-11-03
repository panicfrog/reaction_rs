//! # Reaction Core
//!
//! A MobX-inspired reactive state management system for Rust with automatic thread safety.
//!
//! ## Thread Safety
//!
//! This reaction system automatically handles all thread routing through a dedicated
//! "reaction-scheduler" thread. Users don't need to worry about thread safety - the API
//! is completely thread-transparent and handles all internal thread management.
//!
//! ### Usage Pattern
//!
//! ```rust
//! use reaction_core::scheduler::create_thread_safe_graph;
//! use reaction_core::computed::{create_computed, get_computed_value};
//!
//! // Create a thread-safe graph - all operations are automatically routed
//! let graph = create_thread_safe_graph();
//!
//! // Create computed values - thread routing is automatic
//! let computed_id = create_computed(|| 42);
//!
//! // Access computed values - thread routing is automatic
//! let value = get_computed_value::<i32>(computed_id, &graph)?;
//! ```
//!
//! ## Key Features
//!
//! - **Thread-Safe API**: All operations automatically handle thread routing
//! - **Instance Uniqueness**: Same `ComputedId` always returns the same instance
//! - **Zero-Safety Overhead**: No manual thread management required
//! - **Type Safety**: Compile-time and runtime type checking
//! - **Dependency Tracking**: Automatic dependency tracking and invalidation

pub mod batch;
pub mod computed;
pub mod equality;
pub mod graph;
pub mod observable;
pub mod reaction;
pub mod scheduler;
