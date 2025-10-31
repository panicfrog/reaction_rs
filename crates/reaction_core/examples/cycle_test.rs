use reaction_core::graph::Graph;
use reaction_core::observable::Observable;
use reaction_core::scheduler::ImmediateScheduler;
use std::cell::RefCell;
use std::rc::Rc;

fn main() {
    let mut graph = Graph::new(ImmediateScheduler);

    // Create two observables
    let obs_a = Rc::new(RefCell::new(Observable::new(0)));
    let obs_b = Rc::new(RefCell::new(Observable::new(0)));

    obs_a.borrow_mut().register(&mut graph);
    obs_b.borrow_mut().register(&mut graph);

    let obs_a_clone = obs_a.clone();

    // Create a reaction that depends on obs_a
    let rx_id = graph.create_reaction(
        move |g| {
            println!("Reading obs_a");
            if let Err(e) = obs_a_clone.borrow().get(g) {
                println!("Cycle detected in reaction: {}", e);
                return;
            }
        },
        || {
            println!("Reaction for obs_a fired");
        },
    );

    // Now try to create a cycle: obs_b depends on the reaction
    // This would be a cycle: obs_a -> reaction -> obs_b -> obs_a
    let obs_b_ref = obs_b.borrow();
    println!("Testing cycle detection...");

    // Try to get obs_b during tracking of the reaction
    graph.track_start(rx_id);
    let result = obs_b_ref.get(&mut graph);
    graph.track_end();

    match result {
        Ok(_) => println!("No cycle detected"),
        Err(e) => println!("Cycle correctly detected: {}", e),
    }

    // Test normal dependency (no cycle)
    let obs_c = Rc::new(RefCell::new(Observable::new(42)));
    obs_c.borrow_mut().register(&mut graph);

    let obs_c_clone = obs_c.clone();
    graph.track_start(rx_id);
    let obs_c_ref = obs_c_clone.borrow();
    let result = obs_c_ref.get(&mut graph);
    graph.track_end();

    match result {
        Ok(_) => println!("Normal dependency works fine"),
        Err(e) => println!("Unexpected cycle: {}", e),
    }

    // Final check: does the graph have cycles?
    println!("Graph has cycles: {}", graph.check_for_cycles());
}
