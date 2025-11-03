use std::sync::{Arc, OnceLock, RwLock};
use std::thread::Builder;
use std::sync::mpsc;
use std::collections::HashMap;
use crate::graph::{ComputedId, ObservableId, CycleError, ReactionId};

const REACTION_THREAD_NAME: &str = "reaction-scheduler";

/// Global callback registry for thread-safe function storage
static CALLBACK_REGISTRY: OnceLock<Arc<RwLock<CallbackRegistry>>> = OnceLock::new();

/// Registry for storing thread-safe callback functions
pub struct CallbackRegistry {
    computed_functions: HashMap<u64, Box<dyn Fn() -> Box<dyn std::any::Any + Send + Sync> + Send + Sync>>,
    reaction_track_functions: HashMap<u64, Box<dyn Fn() + Send + Sync>>,
    reaction_effect_functions: HashMap<u64, Box<dyn Fn() + Send + Sync>>,
    next_function_id: u64,
}

impl CallbackRegistry {
    pub fn new() -> Self {
        Self {
            computed_functions: HashMap::new(),
            reaction_track_functions: HashMap::new(),
            reaction_effect_functions: HashMap::new(),
            next_function_id: 1,
        }
    }

    pub fn get_global() -> &'static Arc<RwLock<CallbackRegistry>> {
        CALLBACK_REGISTRY.get_or_init(|| {
            Arc::new(RwLock::new(CallbackRegistry::new()))
        })
    }

    /// Register a computed function and return its ID
    pub fn register_computed_function<F, R>(&mut self, f: F) -> u64
    where
        F: Fn() -> R + Send + Sync + 'static,
        R: std::any::Any + Send + Sync + 'static,
    {
        let id = self.next_function_id;
        self.next_function_id += 1;
        self.computed_functions.insert(id, Box::new(move || Box::new(f())));
        id
    }

    /// Register a reaction track function and return its ID
    pub fn register_reaction_track_function<F>(&mut self, f: F) -> u64
    where
        F: Fn() + Send + Sync + 'static,
    {
        let id = self.next_function_id;
        self.next_function_id += 1;
        self.reaction_track_functions.insert(id, Box::new(f));
        id
    }

    /// Register a reaction effect function and return its ID
    pub fn register_reaction_effect_function<F>(&mut self, f: F) -> u64
    where
        F: Fn() + Send + Sync + 'static,
    {
        let id = self.next_function_id;
        self.next_function_id += 1;
        self.reaction_effect_functions.insert(id, Box::new(f));
        id
    }

    /// Execute a computed function by ID
    pub fn execute_computed_function(&self, function_id: u64) -> Option<Box<dyn std::any::Any + Send + Sync>> {
        self.computed_functions.get(&function_id).map(|f| f())
    }

    /// Execute a reaction track function by ID
    pub fn execute_reaction_track_function(&self, function_id: u64) {
        if let Some(f) = self.reaction_track_functions.get(&function_id) {
            f();
        }
    }

    /// Execute a reaction effect function by ID
    pub fn execute_reaction_effect_function(&self, function_id: u64) {
        if let Some(f) = self.reaction_effect_functions.get(&function_id) {
            f();
        }
    }
}

/// Global reaction system scheduler
static GLOBAL_REACTION_SCHEDULER: OnceLock<Arc<ReactionSystemScheduler>> = OnceLock::new();

/// Get the global reaction system scheduler
pub fn get_global_scheduler() -> &'static Arc<ReactionSystemScheduler> {
    GLOBAL_REACTION_SCHEDULER.get_or_init(|| {
        Arc::new(ReactionSystemScheduler::new())
    })
}

/// Execute an operation on the reaction scheduler thread and return the result
#[deprecated(note = "Use ThreadSafeGraph methods instead for automatic thread routing")]
pub fn execute_on_reaction_thread<F, R>(_operation: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    // This is now deprecated - use ThreadSafeGraph instead
    unimplemented!("Use ThreadSafeGraph methods instead")
}

/// Create a ThreadSafeGraph that automatically handles thread routing
pub fn create_thread_safe_graph() -> crate::graph::ThreadSafeGraph {
    crate::graph::ThreadSafeGraph::new()
}

/// Create a Graph that runs on the reaction scheduler thread
#[deprecated(note = "Use create_thread_safe_graph instead for automatic thread management")]
pub fn create_graph<S: Scheduler + Send + 'static>(scheduler: S) -> crate::graph::Graph<S> {
    // Note: Graph creation is not thread-safe, so we create it here
    // and document that operations should be performed on the reaction thread
    crate::graph::Graph::new(scheduler)
}

/// Messages that can be sent to the reaction scheduler thread
pub enum Message {
    AllocObservableId { response: mpsc::Sender<ObservableId> },
    AllocComputedId { response: mpsc::Sender<ComputedId> },
    GetComputedValue {
        id: ComputedId,
        response: mpsc::Sender<Result<Box<dyn std::any::Any + Send + Sync>, CycleError>>,
    },
    CreateComputed {
        function_id: u64,
        response: mpsc::Sender<ComputedId>,
    },
    CreateReaction {
        track_function_id: u64,
        effect_function_id: u64,
        response: mpsc::Sender<ReactionId>,
    },
    InvalidateObservable { id: ObservableId },
    Flush,
}

/// The reaction system scheduler that ensures all operations happen on a single dedicated thread
pub struct ReactionSystemScheduler {
    sender: mpsc::Sender<Message>,
    // Keep the actual Graph on the reaction thread
    graph: Option<crate::graph::Graph<ImmediateScheduler>>,
}

impl ReactionSystemScheduler {
    pub fn new() -> Self {
        let (sender, receiver) = mpsc::channel::<Message>();

        Builder::new()
            .name(REACTION_THREAD_NAME.to_string())
            .spawn(move || {
                // Create the Graph on the reaction thread
                let mut graph = crate::graph::Graph::new(ImmediateScheduler);
                let callback_registry = CallbackRegistry::get_global();

                while let Ok(message) = receiver.recv() {
                    match message {
                        Message::AllocObservableId { response } => {
                            let id = graph.alloc_observable_id();
                            let _ = response.send(id);
                        }
                        Message::AllocComputedId { response } => {
                            let id = graph.alloc_computed_id();
                            let _ = response.send(id);
                        }
                        Message::GetComputedValue { id, response } => {
                            // Get the function ID from the graph and execute it
                            if let Some(function_id) = graph.computed_fns.get(&id) {
                                let registry = callback_registry.read().unwrap();
                                if let Some(result) = registry.execute_computed_function(*function_id) {
                                    let _ = response.send(Ok(result));
                                } else {
                                    let _ = response.send(Err(CycleError::ComputedReactionCycle {
                                        from: id,
                                        to: ReactionId(0),
                                    }));
                                }
                            } else {
                                let _ = response.send(Err(CycleError::ComputedReactionCycle {
                                    from: id,
                                    to: ReactionId(0),
                                }));
                            }
                        }
                        Message::CreateComputed { function_id, response } => {
                            let id = graph.create_computed_with_function(function_id);
                            let _ = response.send(id);
                        }
                        Message::CreateReaction { track_function_id, effect_function_id, response } => {
                            let id = graph.create_reaction_with_functions(track_function_id, effect_function_id);
                            let _ = response.send(id);
                        }
                        Message::InvalidateObservable { id } => {
                            graph.invalidate_observable(id);
                        }
                        Message::Flush => {
                            graph.flush_with_callbacks(&callback_registry);
                        }
                    }
                }
            })
            .expect("Failed to create reaction-scheduler thread");

        Self {
            sender,
            graph: None, // Graph lives only on the reaction thread
        }
    }

    /// Send a message to the reaction thread
    pub fn send_message(&self, message: Message) {
        let _ = self.sender.send(message);
    }
}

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
    fn schedule_flush(&self) {
        // ImmediateScheduler doesn't need to do anything - reactions are flushed immediately
    }
}
