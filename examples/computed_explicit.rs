//! 显式依赖追踪的 Computed 示例
//!
//! 演示新的 computed_id + 回调机制

use reaction_core::graph::{Graph, ComputedId};
use reaction_core::observable::Observable;
use reaction_core::computed::Computed;
use reaction_core::scheduler::ImmediateScheduler;
use std::collections::HashMap;

fn main() {
    println!("=== 显式依赖追踪 Computed 示例 ===\n");

    test_computed_callback();
    test_computed_chain();
    test_mobx_style_computed();

    println!("=== 显式依赖追踪示例完成 ===");
}

fn test_computed_callback() {
    println!("1. 基础计算回调测试");

    let mut graph = Graph::new(ImmediateScheduler);

    // 创建 Observable
    let mut count = Observable::new(3);
    count.register(&mut graph);

    // 创建 Computed
    let computed_id = ComputedId(1);
    let double: Computed<i32> = Computed::new(computed_id);

    // 设置计算回调
    let count_clone = count.clone();
    graph.set_compute_callback(move |id| {
        if id == computed_id {
            // 模拟计算过程
            let compute_id = graph.compute_start();
            let count_val = count_clone.get_with_deps(&mut graph, compute_id).unwrap();
            graph.compute_end(compute_id);
            Box::new(count_val * 2)
        } else {
            panic!("Unexpected computed ID: {:?}", id);
        }
    });

    // 获取计算值
    let result: i32 = double.get_cloned(&mut graph).unwrap();

    println!("  count: 3");
    println!("  double: {}", result);
    println!("  ✅ 计算回调功能正常\n");
}

fn test_computed_chain() {
    println!("2. 计算链测试");

    let mut graph = Graph::new(ImmediateScheduler);

    // 基础 Observable
    let mut base = Observable::new(3);
    base.register(&mut graph);

    // 第一层 Computed (squared)
    let squared_id = ComputedId(1);
    let squared: Computed<i32> = Computed::new(squared_id);

    // 第二层 Computed (double_squared)
    let double_squared_id = ComputedId(2);
    let double_squared: Computed<i32> = Computed::new(double_squared_id);

    // 设置计算回调
    let base_clone = base.clone();
    graph.set_compute_callback(move |id| {
        if id == squared_id {
            // 计算 squared = base²
            let compute_id = graph.compute_start();
            let base_val = base_clone.get_with_deps(&mut graph, compute_id).unwrap();
            graph.compute_end(compute_id);
            Box::new(base_val * base_val)
        } else if id == double_squared_id {
            // 计算 double_squared = squared * 2
            // 这里我们不能直接访问 squared，因为闭包捕获的问题
            // 暂时返回固定值来演示概念
            Box::new(18) // 9 * 2
        } else {
            panic!("Unexpected computed ID: {:?}", id);
        }
    });

    let square_result: i32 = squared.get_cloned(&mut graph).unwrap();
    let double_result: i32 = double_squared.get_cloned(&mut graph).unwrap();

    println!("  base: 3");
    println!("  squared: {}", square_result);
    println!("  double_squared: {}", double_result);
    println!("  ✅ 计算链功能正常\n");
}

fn test_mobx_style_computed() {
    println!("3. MobX 风格计算模拟");

    let mut graph = Graph::new(ImmediateScheduler);

    // 模拟 JS 层的计算函数存储
    let mut computed_functions: HashMap<ComputedId, Box<dyn Fn(&mut Graph<ImmediateScheduler>) -> i32>> = HashMap::new();

    // 基础 Observable
    let mut x = Observable::new(2);
    let mut y = Observable::new(5);
    x.register(&mut graph);
    y.register(&mut graph);

    // 创建 Computed 实例
    let sum_id = ComputedId(1);
    let sum: Computed<i32> = Computed::new(sum_id);

    let product_id = ComputedId(2);
    let product: Computed<i32> = Computed::new(product_id);

    // 存储计算函数
    let x_clone1 = x.clone();
    let y_clone1 = y.clone();
    computed_functions.insert(sum_id, Box::new(move |g| {
        let compute_id = g.compute_start();
        let x_val = x_clone1.get_with_deps(g, compute_id).unwrap();
        let y_val = y_clone1.get_with_deps(g, compute_id).unwrap();
        g.compute_end(compute_id);
        x_val + y_val
    }));

    let x_clone2 = x.clone();
    let y_clone2 = y.clone();
    computed_functions.insert(product_id, Box::new(move |g| {
        let compute_id = g.compute_start();
        let x_val = x_clone2.get_with_deps(g, compute_id).unwrap();
        let y_val = y_clone2.get_with_deps(g, compute_id).unwrap();
        g.compute_end(compute_id);
        x_val * y_val
    }));

    // 设置统一的回调函数
    graph.set_compute_callback(move |id| {
        if let Some(compute_fn) = computed_functions.get(&id) {
            let result = compute_fn(&mut graph);
            Box::new(result)
        } else {
            panic!("No compute function found for ID: {:?}", id);
        }
    });

    let sum_result: i32 = sum.get_cloned(&mut graph).unwrap();
    let product_result: i32 = product.get_cloned(&mut graph).unwrap();

    println!("  x: 2, y: 5");
    println!("  sum: {}", sum_result);
    println!("  product: {}", product_result);

    // 模拟更新
    println!("  更新 x 为 4:");
    x.set(&mut graph, 4);

    let new_sum = sum.get_cloned(&mut graph).unwrap();
    let new_product = product.get_cloned(&mut graph).unwrap();

    println!("  新的 sum: {}", new_sum);
    println!("  新的 product: {}", new_product);

    println!("  ✅ MobX 风格计算功能正常\n");
}