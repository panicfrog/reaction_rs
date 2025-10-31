//! 基准测试主入口
//!
//! 提供对 reaction_core 的性能基准测试，包括：
//! - 基础操作性能（读/写/跟踪/失效）
//! - 大规模依赖图性能测试
//! - 批处理性能验证
//! - 响应式系统性能测试

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use reaction_core::graph::Graph;
use reaction_core::observable::Observable;
use reaction_core::scheduler::ImmediateScheduler;

fn bench_basic_operations(c: &mut Criterion) {
    let mut group = c.benchmark_group("basic_operations");

    group.bench_function("observable_creation", |b| {
        b.iter(|| {
            let _obs = Observable::new(black_box(42));
        });
    });

    group.bench_function("graph_creation", |b| {
        b.iter(|| {
            let _graph = Graph::new(ImmediateScheduler);
        });
    });

    group.bench_function("observable_registration", |b| {
        b.iter(|| {
            let mut graph = Graph::new(ImmediateScheduler);
            let mut obs = Observable::new(0);
            obs.register(&mut graph);
        });
    });

    group.finish();
}

fn bench_reactive_operations(c: &mut Criterion) {
    let mut group = c.benchmark_group("reactive_operations");

    group.bench_function("reaction_creation", |b| {
        b.iter(|| {
            let mut graph = Graph::new(ImmediateScheduler);
            let mut obs = Observable::new(0);
            obs.register(&mut graph);

            let obs_for_reaction = obs.clone();
            let _handle = graph.reaction(
                move |g| {
                    let _ = obs_for_reaction.get(g).unwrap();
                },
                move || {
                    // simple effect
                },
            );
        });
    });

    group.bench_function("observable_access", |b| {
        let mut graph = Graph::new(ImmediateScheduler);
        let mut obs = Observable::new(42);
        obs.register(&mut graph);

        b.iter(|| {
            let _ = obs.get(&mut graph).unwrap();
        });
    });

    group.bench_function("observable_write", |b| {
        let mut graph = Graph::new(ImmediateScheduler);
        let mut obs = Observable::new(0);
        obs.register(&mut graph);

        b.iter(|| {
            obs.set(&mut graph, black_box(42));
        });
    });

    group.finish();
}

fn bench_large_graph(c: &mut Criterion) {
    let mut group = c.benchmark_group("large_graph");

    group.bench_function("create_10k_observables", |b| {
        b.iter(|| {
            let mut graph = Graph::new(ImmediateScheduler);
            for i in 0..10_000 {
                let mut obs = Observable::new(i);
                obs.register(&mut graph);
            }
        });
    });

    group.bench_function("create_1k_reactions", |b| {
        b.iter(|| {
            let mut graph = Graph::new(ImmediateScheduler);
            let mut observables = Vec::new();

            // 创建 1000 个 observables
            for i in 0..1000 {
                let mut obs = Observable::new(i);
                obs.register(&mut graph);
                observables.push(obs);
            }

            // 创建 1000 个 reactions，每个跟踪一个 observable
            for obs in observables {
                let obs_for_reaction = obs.clone();
                let _handle = graph.reaction(
                    move |g| {
                        let _ = obs_for_reaction.get(g).unwrap();
                    },
                    move || {
                        // effect
                    },
                );
            }
        });
    });

    group.finish();
}

fn bench_batch_operations(c: &mut Criterion) {
    let mut group = c.benchmark_group("batch_operations");

    group.bench_function("individual_writes_100", |b| {
        b.iter(|| {
            let mut graph = Graph::new(ImmediateScheduler);
            let mut obs = Observable::new(0);
            obs.register(&mut graph);

            for i in 1..=100 {
                obs.set(&mut graph, i);
            }
        });
    });

    group.bench_function("batch_writes_100", |b| {
        b.iter(|| {
            let mut graph = Graph::new(ImmediateScheduler);
            let mut obs = Observable::new(0);
            obs.register(&mut graph);

            graph.begin_batch();
            for i in 1..=100 {
                obs.set(&mut graph, i);
            }
            graph.end_batch();
        });
    });

    group.finish();
}

criterion_group!(
    benches,
    bench_basic_operations,
    bench_reactive_operations,
    bench_large_graph,
    bench_batch_operations
);

criterion_main!(benches);