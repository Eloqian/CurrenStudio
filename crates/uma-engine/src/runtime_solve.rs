//! The settings and the network, shared by frame processing and the capture worker.
mod uaf_dates;
use crate::EngineService;
use std::sync::{Arc, RwLock};
use uma_brain::UafSolver;
use uma_core::AppConfig;

pub(crate) use uaf_dates::bind_uaf_dates;

#[derive(Clone)]
pub(crate) struct SolveRuntime {
    config: Arc<RwLock<AppConfig>>,
    uaf_solver: Arc<RwLock<Option<Arc<UafSolver>>>>,
}

impl SolveRuntime {
    pub(super) fn with_config<T>(&self, read: impl FnOnce(&AppConfig) -> T) -> T {
        read(&self.config.read().expect("config rwlock poisoned"))
    }

    pub(crate) fn uaf_solver(&self) -> Option<Arc<UafSolver>> {
        self.uaf_solver.read().expect("uaf solver poisoned").clone()
    }
}

impl EngineService {
    pub(crate) fn solve_runtime(&self) -> SolveRuntime {
        SolveRuntime { config: self.config.clone(), uaf_solver: self.uaf_solver.clone() }
    }
}
