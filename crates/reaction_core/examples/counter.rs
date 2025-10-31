use reaction_core::graph::Graph;
use reaction_core::observable::Observable;
use reaction_core::scheduler::ImmediateScheduler;
use std::cell::RefCell;
use std::rc::Rc;

fn main() {
    let mut graph = Graph::new(ImmediateScheduler);

    let count = Rc::new(RefCell::new(Observable::new(0)));
    count.borrow_mut().register(&mut graph);

    let c2 = count.clone();
    let _rx = graph.reaction(
        move |g| {
            if let Err(e) = c2.borrow().get(g) {
                eprintln!("Cycle detected: {}", e);
            }
        },
        || {
            println!("reaction fired");
        },
    );

    graph.begin_batch();
    count.borrow_mut().set(&mut graph, 1);
    count.borrow_mut().set(&mut graph, 2);
    count.borrow_mut().set(&mut graph, 3);
    graph.end_batch();
}
