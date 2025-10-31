use crate::graph::Graph;
use crate::scheduler::Scheduler;

pub struct BatchGuard<'a, S: Scheduler + 'static> {
    graph: &'a mut Graph<S>,
}

pub fn begin<S: Scheduler + 'static>(graph: &mut Graph<S>) -> BatchGuard<'_, S> {
    graph.begin_batch();
    BatchGuard { graph }
}

impl<'a, S: Scheduler + 'static> Drop for BatchGuard<'a, S> {
    fn drop(&mut self) {
        self.graph.end_batch();
    }
}
