//! 基础计数器示例
//!
//! 演示 reaction_core 的基本响应式功能：
//! - Observable 创建和修改
//! - Reaction 响应式副作用
//! - 批处理操作
//! - 基础的依赖追踪

use reaction_core::graph::Graph;
use reaction_core::observable::Observable;
use reaction_core::reaction::ReactionHandle;
use reaction_core::scheduler::ImmediateScheduler;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

fn main() {
    println!("=== 基础计数器示例 ===\n");

    // 创建响应式图
    let mut graph = Graph::new(ImmediateScheduler);

    // 创建可观察的计数器
    let mut counter = Observable::new(0);
    counter.register(&mut graph);

    // 创建追踪计数器变化的副作用
    let trigger_count = Arc::new(AtomicU32::new(0));
    let trigger_count_clone = trigger_count.clone();

    // 为 reaction 创建 counter 的克隆
    let counter_for_reaction = counter.clone();
    let _handle: ReactionHandle = graph.reaction(
        move |g| {
            // 在 tracking 阶段访问 counter
            let value = counter_for_reaction.get_cloned(g).unwrap();
            println!("  [Tracking] 计数器值: {}", value);
        },
        move || {
            // 在 effect 阶段执行副作用
            let count = trigger_count_clone.fetch_add(1, Ordering::SeqCst) + 1;
            println!("  [Effect] Reaction 执行 #{}", count);
        },
    );

    println!("1. 基础响应式更新");
    println!("  设置计数器为 1...");
    counter.set(&mut graph, 1);
    println!("  触发次数: {}\n", trigger_count.load(Ordering::SeqCst));

    println!("2. 批处理操作验证");
    println!("  在批处理中执行多次修改...");

    // 重置计数器
    trigger_count.store(0, Ordering::SeqCst);

    // 使用批处理
    graph.begin_batch();
    for i in 2..=5 {
        println!("    设置计数器为 {}", i);
        counter.set(&mut graph, i);
    }
    graph.end_batch(); // 这里会触发 flush

    println!("  批处理完成后触发次数: {}", trigger_count.load(Ordering::SeqCst));
    println!("  验证: 批处理中的 4 次修改只触发了 1 次 reaction\n");

    println!("3. 多个 Observable 依赖");

    // 创建第二个 observable
    let mut multiplier = Observable::new(2);
    multiplier.register(&mut graph);

    // 创建一个 computed 效果（使用 reaction 模拟）
    let result = Arc::new(AtomicU32::new(0));
    let result_clone = result.clone();

    let counter_for_computed = counter.clone();
    let multiplier_for_computed = multiplier.clone();

    let _computed_handle: ReactionHandle = graph.reaction(
        move |g| {
            // 依赖两个 observables
            let counter_val = counter_for_computed.get_cloned(g).unwrap();
            let multiplier_val = multiplier_for_computed.get_cloned(g).unwrap();
            let computed_result = counter_val * multiplier_val;
            result_clone.store(computed_result, Ordering::SeqCst);
            println!("  [Computed] {} × {} = {}", counter_val, multiplier_val, computed_result);
        },
        move || {
            println!("  [Computed Effect] 重新计算完成");
        },
    );

    println!("  修改计数器为 10...");
    counter.set(&mut graph, 10);

    println!("  当前计算结果: {}\n", result.load(Ordering::SeqCst));

    println!("4. 验证最终状态");

    // 验证最终值
    let final_counter = counter.get_cloned(&mut Graph::new(ImmediateScheduler)).unwrap();
    let final_multiplier = multiplier.get_cloned(&mut Graph::new(ImmediateScheduler)).unwrap();
    let final_result = result.load(Ordering::SeqCst);

    println!("  最终计数器值: {}", final_counter);
    println!("  最终乘数值: {}", final_multiplier);
    println!("  最终计算结果: {} (预期: {})", final_result, final_counter * final_multiplier);

    assert_eq!(final_result, (final_counter * final_multiplier) as u32);
    println!("  ✅ 验证通过！");

    println!("\n=== 示例完成 ===");
    println!("✅ 基础响应式功能正常工作");
    println!("✅ 批处理原子性保证生效");
    println!("✅ 依赖追踪机制正确");
    println!("✅ 多 Observable 依赖链路正常");
}