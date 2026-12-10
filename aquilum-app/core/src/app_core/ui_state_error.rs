//! Adapt host task failures at the Core boundary.
use super::TaskFailed;
use crate::ui_state::error::UiStateError;

impl From<TaskFailed> for UiStateError {
    fn from(error: TaskFailed) -> Self {
        Self::Task {
            message: error.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_failure_keeps_the_ui_state_error_payload() {
        let message = "background task failed";
        let error = UiStateError::from(TaskFailed(message.to_owned()));
        assert!(matches!(&error, UiStateError::Task { message: actual } if actual == message));
        assert_eq!(
            serde_json::to_value(&error).unwrap(),
            serde_json::json!({"code": "task", "details": {"message": message}}),
        );
    }
}
