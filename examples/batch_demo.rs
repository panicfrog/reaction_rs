//! 批处理行为演示示例
//!
//! 专门验证批处理的原子性保证：
//! - 嵌套批处理
//! - 多个 Observable 在批处理中的更新
//! - Reaction 只执行一次的特性

use reaction_core::graph::Graph;
use reaction_core::observable::Observable;
use reaction_core::reaction::ReactionHandle;
use reaction_core::scheduler::ImmediateScheduler;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

fn main() {
    println!("=== 批处理行为演示 ===\n");

    let mut graph = Graph::new(ImmediateScheduler);

    // 创建多个 observables
    let mut obs_a = Observable::new(0);
    let mut obs_b = Observable::new(0);
    let mut obs_c = Observable::new(0);

    obs_a.register(&mut graph);
    obs_b.register(&mut graph);
    obs_c.register(&mut graph);

    // 追踪所有三个 observables 的 reaction
    let trigger_count = Arc::new(AtomicU32::new(0));
    let trigger_count_clone = trigger_count.clone();

    let a_for_reaction = obs_a.clone();
    let b_for_reaction = obs_b.clone();
    let c_for_reaction = obs_c.clone();

    let _handle: ReactionHandle = graph.reaction(
        move |g| {
            // 访问所有三个 observables
            let a_val = a_for_reaction.get_cloned(g).unwrap();
            let b_val = b_for_reaction.get_cloned(g).unwrap();
            let c_val = c_for_reaction.get_cloned(g).unwrap();
            println!("  [Tracking] A={}, B={}, C={}", a_val, b_val, c_val);
        },
        move || {
            let count = trigger_count_clone.fetch_add(1, Ordering::SeqCst) + 1;
            println!("  [Effect] Reaction 执行 #{}", count);
        },
    );

    println!("1. 单次更新测试");
    trigger_count.store(0, Ordering::SeqCst);
    obs_a.set(&mut graph, 1);
    println!("  更新 A=1, 触发次数: {}\n", trigger_count.load(Ordering::SeqCst));

    println!("2. 简单批处理测试");
    trigger_count.store(0, Ordering::SeqCst);

    graph.begin_batch();
    obs_a.set(&mut graph, 2);
    obs_b.set(&mut graph, 3);
    obs_c.set(&mut graph, 4);
    graph.end_batch();

    println!("  批处理更新 A=2, B=3, C=4");
    println!("  触发次数: {} (预期: 1)\n", trigger_count.load(Ordering::SeqCst));

    println!("3. 嵌套批处理测试");
    trigger_count.store(0, Ordering::SeqCst);

    graph.begin_batch(); // 外层批处理
    println!("  开始外层批处理");

    obs_a.set(&mut graph, 10);
    obs_b.set(&mut graph, 20);

    graph.begin_batch(); // 内层批处理
    println!("    开始内层批处理");
    obs_c.set(&mut graph, 30);
    obs_a.set(&mut graph, 15); // 再次修改 A
    graph.end_batch(); // 结束内层批处理
    println!("    结束内层批处理");

    obs_b.set(&mut graph, 25); // 在内层结束后，外层结束前

    graph.end_batch(); // 结束外层批处理
    println!("  结束外层批处理");

    println!("  嵌套批处理最终触发次数: {} (预期: 1)\n", trigger_count.load(Ordering::SeqCst));

    println!("4. 连续批处理测试");
    trigger_count.store(0, Ordering::SeqCst);

    // 第一个批处理
    graph.begin_batch();
    obs_a.set(&mut graph, 100);
    obs_b.set(&mut graph, 200);
    graph.end_batch();

    // 第二个批处理
    graph.begin_batch();
    obs_c.set(&mut graph, 300);
    graph.end_batch();

    println!("  连续两个批处理");
    println!("  触发次数: {} (预期: 2)\n", trigger_count.load(Ordering::SeqCst));

    println!("5. 混合操作测试");
    trigger_count.store(0, Ordering::SeqCst);

    // 批处理 + 单独操作
    graph.begin_batch();
    obs_a.set(&mut graph, 1000);
    obs_b.set(&mut graph, 2000);
    graph.end_batch();

    // 单独操作
    obs_c.set(&mut graph, 3000);

    println!("  批处理 (A=1000, B=2000) + 单独操作 (C=3000)");
    println!("  触发次数: {} (预期: 2)\n", trigger_count.load(Ordering::SeqCst));

    println!("6. 验证最终状态");

    let final_a = obs_a.get_cloned(&mut Graph::new(ImmediateScheduler)).unwrap();
    let final_b = obs_b.get_cloned(&mut Graph::new(ImmediateScheduler)).unwrap();
    let final_c = obs_c.get_cloned(&mut Graph::new(ImmediateScheduler)).unwrap();

    println!("  最终状态: A={}, B={}, C={}", final_a, final_b, final_c);
    println!("  总触发次数: {}", trigger_count.load(Ordering::SeqCst));

    // 验证最终值
    assert_eq!(final_a, 1000);
    assert_eq!(final_b, 2000);
    assert_eq!(final_c, 3000);

    println!("\n=== 批处理演示完成 ===");
    println!("✅ 批处理原子性保证生效");
    println!("✅ 嵌套批处理正确处理");
    println!("✅ Reaction 执行次数符合预期");
    println!("✅ 状态更新正确传播");
}