//! 集成测试
//!
//! 测试 reaction_core 的核心功能和集成场景

use reaction_core::graph::Graph;
use reaction_core::observable::Observable;
use reaction_core::reaction::ReactionHandle;
use reaction_core::scheduler::ImmediateScheduler;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

#[test]
fn test_basic_observable_reaction() {
    let mut graph = Graph::new(ImmediateScheduler);

    // 创建一个 Observable，我们将从 reaction 外部修改它
    let mut source = Observable::new(0);
    source.register(&mut graph);

    // 使用 Arc<AtomicU32> 来避免借用问题
    let triggered = Arc::new(AtomicU32::new(0));
    let triggered_clone = triggered.clone();

    // 创建 reaction，在其中移动 source 的所有权
    let source_for_reaction = source.clone();
    let _handle: ReactionHandle = graph.reaction(
        move |g| {
            // 在 tracking 阶段访问 source
            let _ = source_for_reaction.get(g).unwrap();
        },
        move || {
            // 在 effect 阶段记录触发
            triggered_clone.store(1, Ordering::SeqCst);
        },
    );

    // 修改原始 source 的值
    source.set(&mut graph, 1);

    // 验证 reaction 被触发
    assert_eq!(triggered.load(Ordering::SeqCst), 1);
}

#[test]
fn test_batch_behavior() {
    let mut graph = Graph::new(ImmediateScheduler);
    let mut counter = Observable::new(0);
    counter.register(&mut graph);

    let trigger_count = Arc::new(AtomicU32::new(0));
    let trigger_count_clone = trigger_count.clone();

    // 为 reaction 创建 counter 的克隆
    let counter_for_reaction = counter.clone();
    let _handle: ReactionHandle = graph.reaction(
        move |g| {
            let _ = counter_for_reaction.get(g).unwrap();
        },
        move || {
            trigger_count_clone.fetch_add(1, Ordering::SeqCst);
        },
    );

    // 手动执行批处理，避免借用冲突
    graph.begin_batch();
    for i in 1..=10 {
        counter.set(&mut graph, i);
    }
    graph.end_batch(); // 这会触发 flush

    // 验证 reaction 只执行了一次
    assert_eq!(trigger_count.load(Ordering::SeqCst), 1);

    // 验证最终值正确
    let mut test_graph = Graph::new(ImmediateScheduler);
    let final_value = counter.get(&mut test_graph).unwrap();
    assert_eq!(*final_value, 10);
}

#[test]
fn test_computed_caching() {
    // TODO: 当实现 Computed 后添加此测试
    // 验证计算属性的缓存机制
}

#[test]
fn test_cycle_detection() {
    // TODO: 实现环检测测试
    // 验证循环依赖被正确检测
}

#[test]
fn test_large_scale_performance() {
    let mut graph = Graph::new(ImmediateScheduler);

    // 创建 observables
    let mut observables: Vec<Observable<i32>> = (0..100)
        .map(|i| {
            let mut obs = Observable::new(i);
            obs.register(&mut graph);
            obs
        })
        .collect();

    // 创建 reactions，每个 reaction 跟踪一个 observable
    let handles: Vec<_> = observables
        .iter()
        .take(50)
        .enumerate()
        .map(|(_i, obs)| {
            let obs_for_reaction = obs.clone();
            graph.reaction(
                move |g| {
                    let _ = obs_for_reaction.get(g).unwrap();
                },
                move || {
                    // effect - 简单的计数或日志
                },
            )
        })
        .collect();

    // 批量修改前10个 observables
    for obs in observables.iter_mut().take(10) {
        obs.set(&mut graph, 999);
    }

    // 清理
    for handle in handles {
        handle.dispose(&mut graph);
    }

    println!("Large scale test completed - 100 observables, 50 reactions created");
}