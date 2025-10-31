use crate::graph::{Graph, ReactionId};
use crate::scheduler::Scheduler;

pub struct ReactionHandle {
    pub id: ReactionId,
}

impl ReactionHandle {
    pub fn dispose<S: Scheduler>(self, _graph: &mut Graph<S>) {}
}

impl<S: Scheduler + 'static> Graph<S> {
    pub fn reaction<FT, FE>(&mut self, track: FT, effect: FE) -> ReactionHandle
    where
        FT: FnMut(&mut Graph<S>) + 'static,
        FE: FnMut() + 'static,
    {
        let id = self.create_reaction(track, effect);
        ReactionHandle { id }
    }
}
