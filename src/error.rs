use thiserror::Error;

#[allow(unused)]
#[derive(PartialEq, Eq, Debug, Error)]
pub enum AllocationError {
    #[error("Failed to find a memory block of sufficient size")]
    FailedToFit,

    #[error("Run out of memory")]
    NotAvailableMemory,
}
