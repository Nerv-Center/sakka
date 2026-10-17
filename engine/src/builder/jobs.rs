//! Bounded, process-local results for manually requested rebuilds.
//! Content publication remains durable; a restart invalidates these status IDs.

use crate::builder::BuildReport;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const ACTIVE_LIMIT: usize = 64;
const COMPLETED_LIMIT: usize = 64;
const RETENTION: Duration = Duration::from_secs(3600);

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BuildStatus {
    Queued,
    Building,
    Succeeded,
    Failed,
}

#[derive(Debug, Clone, serde::Serialize, schemars::JsonSchema)]
pub struct BuildOperation {
    pub id: String,
    pub status: BuildStatus,
    pub result: Option<BuildReport>,
    pub error: Option<String>,
}

struct Job {
    ticket: u64,
    operation: BuildOperation,
    finished: Option<Instant>,
}

#[derive(Default)]
pub(super) struct Jobs {
    records: VecDeque<Job>,
}

impl Jobs {
    fn prune(&mut self, now: Instant) {
        self.records.retain(|job| {
            job.finished
                .is_none_or(|end| now.duration_since(end) < RETENTION)
        });
        let mut excess = self
            .records
            .iter()
            .filter(|job| job.finished.is_some())
            .count()
            .saturating_sub(COMPLETED_LIMIT);
        self.records.retain(|job| {
            if job.finished.is_some() && excess > 0 {
                excess -= 1;
                false
            } else {
                true
            }
        });
    }

    pub fn accept(&mut self, ticket: u64) -> Option<BuildOperation> {
        self.prune(Instant::now());
        if self
            .records
            .iter()
            .filter(|job| job.finished.is_none())
            .count()
            >= ACTIVE_LIMIT
        {
            return None;
        }
        let operation = BuildOperation {
            id: uuid::Uuid::new_v4().to_string(),
            status: BuildStatus::Queued,
            result: None,
            error: None,
        };
        self.records.push_back(Job {
            ticket,
            operation: operation.clone(),
            finished: None,
        });
        Some(operation)
    }

    pub fn get(&mut self, id: &str) -> Option<BuildOperation> {
        self.prune(Instant::now());
        self.records
            .iter()
            .find(|job| job.operation.id == id)
            .map(|job| job.operation.clone())
    }

    pub fn building(&mut self, through: u64) {
        for job in &mut self.records {
            if job.ticket <= through && job.finished.is_none() {
                job.operation.status = BuildStatus::Building;
            }
        }
    }

    pub fn complete(&mut self, through: u64, result: &Result<BuildReport, String>) {
        for job in &mut self.records {
            if job.ticket > through || job.finished.is_some() {
                continue;
            }
            match result {
                Ok(report) => {
                    job.operation.status = BuildStatus::Succeeded;
                    job.operation.result = Some(report.clone());
                }
                Err(_) => {
                    job.operation.status = BuildStatus::Failed;
                    job.operation.error = Some("Build failed. Check the server logs.".into());
                }
            }
            job.finished = Some(Instant::now());
        }
        self.prune(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_requests_do_not_inherit_an_earlier_result_or_private_error() {
        let mut jobs = Jobs::default();
        let first = jobs.accept(1).unwrap();
        jobs.building(1);
        let second = jobs.accept(2).unwrap();
        jobs.complete(1, &Err("secret filesystem path".into()));
        let failed = jobs.get(&first.id).unwrap();
        assert_eq!(failed.status, BuildStatus::Failed);
        assert_eq!(
            failed.error.as_deref(),
            Some("Build failed. Check the server logs.")
        );
        assert!(failed.result.is_none());
        assert_eq!(jobs.get(&second.id).unwrap().status, BuildStatus::Queued);
        jobs.complete(2, &Ok(BuildReport::default()));
        assert_eq!(jobs.get(&first.id).unwrap().status, BuildStatus::Failed);
        assert_eq!(jobs.get(&second.id).unwrap().status, BuildStatus::Succeeded);
    }

    #[test]
    fn pending_jobs_are_bounded_and_not_evicted_by_completed_history() {
        let mut jobs = Jobs::default();
        let pending = jobs.accept(u64::MAX).unwrap();
        for ticket in 0..63 {
            assert!(jobs.accept(ticket).is_some());
        }
        assert!(jobs.accept(64).is_none());
        jobs.complete(63, &Ok(BuildReport::default()));
        let oldest = jobs.records[1].operation.id.clone();
        for ticket in 64..130 {
            jobs.accept(ticket).unwrap();
            jobs.complete(ticket, &Ok(BuildReport::default()));
        }
        assert!(jobs.get(&oldest).is_none());
        assert_eq!(jobs.get(&pending.id).unwrap().status, BuildStatus::Queued);
        assert_eq!(jobs.records.len(), 65);
        jobs.prune(Instant::now() + RETENTION);
        assert_eq!(jobs.records.len(), 1);
    }
}
