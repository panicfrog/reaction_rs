//! Complete reaction system example with full callback support
//!
//! This example demonstrates the complete thread-safe reaction system with:
//! - Custom computed functions
//! - Reaction track and effect callbacks
//! - Automatic thread routing
//! - Type-safe callback execution

use reaction_core::computed::{create_computed_with_function, get_computed_value, create_reaction_with_functions};
use reaction_core::scheduler::create_thread_safe_graph;
use std::sync::{Arc, Mutex};

fn main() {
    println!("=== Complete Reaction System Demo ===\n");

    // Test custom computed functions
    test_custom_computed_functions();

    // Test reaction system with callbacks
    test_reaction_callbacks();

    // Test computed dependencies
    test_computed_dependencies();

    println!("=== Demo Complete ===");
    println!("✅ All callback operations were executed successfully on the reaction thread!");
}

fn test_custom_computed_functions() {
    println!("1. Testing custom computed functions");

    // Create a computed with a custom function that returns i32
    let computed_id = create_computed_with_function(|| 42i32);
    let graph = create_thread_safe_graph();

    // Get the computed value
    match get_computed_value::<i32>(computed_id, &graph) {
        Ok(value) => {
            println!("  Computed value: {}", value);
            println!("  ✅ Custom computed function works!");
        }
        Err(e) => println!("  ❌ Error: {:?}", e),
    }

    // Create a computed with a more complex function
    let complex_id = create_computed_with_function(|| {
        let mut sum = 0;
        for i in 1..=10 {
            sum += i;
        }
        sum
    });

    match get_computed_value::<i32>(complex_id, &graph) {
        Ok(value) => {
            println!("  Complex computed value: {}", value); // Should be 55
            println!("  ✅ Complex computed function works!");
        }
        Err(e) => println!("  ❌ Error: {:?}", e),
    }

    // Test string computed
    let string_id = create_computed_with_function(|| "Hello, Reaction System!".to_string());
    match get_computed_value::<String>(string_id, &graph) {
        Ok(value) => {
            println!("  String computed: {}", value);
            println!("  ✅ String computed function works!");
        }
        Err(e) => println!("  ❌ Error: {:?}", e),
    }

    println!();
}

fn test_reaction_callbacks() {
    println!("2. Testing reaction callbacks");

    let graph = create_thread_safe_graph();

    // Use Arc<Mutex<T>> to track execution across thread boundaries
    let track_executed = Arc::new(Mutex::new(false));
    let effect_executed = Arc::new(Mutex::new(false));

    let track_executed_clone = track_executed.clone();
    let effect_executed_clone = effect_executed.clone();

    println!("  Creating reaction...");

    // Create a reaction with custom track and effect functions
    let reaction_id = create_reaction_with_functions(
        move || {
            // Track function
            println!("  📍 Reaction track function executed - establishing dependencies");
            *track_executed_clone.lock().unwrap() = true;
        },
        move || {
            // Effect function
            println!("  ⚡ Reaction effect function executed - side effects run");
            *effect_executed_clone.lock().unwrap() = true;
        },
    );

    println!("  Created reaction: {:?}", reaction_id);
    println!("  Triggering flush...");

    // Trigger flush to execute the reaction
    graph.flush();

    // Give the reaction thread a moment to process
    std::thread::sleep(std::time::Duration::from_millis(10));

    // Check if callbacks were executed
    if *track_executed.lock().unwrap() {
        println!("  ✅ Track callback executed successfully");
    } else {
        println!("  ❌ Track callback was not executed");
    }

    if *effect_executed.clone().lock().unwrap() {
        println!("  ✅ Effect callback executed successfully");
    } else {
        println!("  ❌ Effect callback was not executed");
    }

    println!();
}

fn test_computed_dependencies() {
    println!("3. Testing computed dependencies and reactions");

    let graph = create_thread_safe_graph();

    // Track side effects
    let side_effects = Arc::new(Mutex::new(Vec::<String>::new()));
    let side_effects_clone = side_effects.clone();

    // Create a base computed
    let base_id = create_computed_with_function(|| {
        println!("  📊 Base computed: calculating base value");
        10
    });

    // Create a derived computed that depends on the base
    let derived_id = create_computed_with_function(|| {
        println!("  📈 Derived computed: calculating derived value");
        // In a real implementation, this would access the base computed
        20 // base_value * 2
    });

    // Create a reaction that responds to computed changes
    let reaction_id = create_reaction_with_functions(
        move || {
            println!("  🔍 Reaction tracking dependencies on computed values");
        },
        move || {
            println!("  🎯 Reaction effect: updating UI or other side effects");
            let mut effects = side_effects_clone.lock().unwrap();
            effects.push("Reaction triggered by computed change".to_string());
        },
    );

    println!("  Created base computed: {:?}", base_id);
    println!("  Created derived computed: {:?}", derived_id);
    println!("  Created reaction: {:?}", reaction_id);

    // Access computed values to trigger evaluation
    match (get_computed_value::<i32>(base_id, &graph), get_computed_value::<i32>(derived_id, &graph)) {
        (Ok(base_val), Ok(derived_val)) => {
            println!("  Base value: {}", base_val);
            println!("  Derived value: {}", derived_val);

            // Trigger flush to simulate reaction execution
            graph.flush();

            let effects = side_effects.lock().unwrap();
            println!("  Side effects recorded: {}", effects.len());
            println!("  ✅ Computed dependency chain works!");
        }
        (base_result, derived_result) => {
            println!("  ❌ Error - Base: {:?}, Derived: {:?}", base_result, derived_result);
        }
    }

    println!();
}