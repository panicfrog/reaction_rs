pub trait Scheduler {
    fn schedule_flush(&self);
    fn is_scheduled(&self) -> bool {
        false
    }
    fn cancel_if_needed(&self) {}
}

#[derive(Clone, Default)]
pub struct ImmediateScheduler;
impl Scheduler for ImmediateScheduler {
    fn schedule_flush(&self) {}
}
