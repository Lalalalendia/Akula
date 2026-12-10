//! Adapt host task failures at the Core boundary without upward Search dependencies.
use super::TaskFailed;
use crate::search::error::SearchError;

impl std::fmt::Display for TaskFailed {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl From<TaskFailed> for SearchError {
    fn from(error: TaskFailed) -> Self {
        Self::task(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_failure_retains_the_search_error_contract() {
        let message = "background task failed";
        let failure = TaskFailed(message.to_owned());
        assert_eq!(failure.to_string(), message);
        let error = SearchError::from(failure);
        assert!(matches!(&error, SearchError::Task { message: actual } if actual == message));
        assert_eq!(error.to_string(), message);
        assert_eq!(
            serde_json::to_value(&error).unwrap(),
            serde_json::json!({"code": "task", "details": {"message": message}}),
        );
    }
}
