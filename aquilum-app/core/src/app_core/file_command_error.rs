//! Host task failures are adapted at the Core boundary, not in the file layer.
use super::TaskFailed;
use crate::files::error::FileCommandError;

impl From<TaskFailed> for FileCommandError {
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
    fn host_failure_retains_the_file_error_contract() {
        let message = "background task failed";
        let error = FileCommandError::from(TaskFailed(message.to_owned()));
        assert!(matches!(&error, FileCommandError::Task { message: actual } if actual == message));
        assert_eq!(error.to_string(), message);
        assert_eq!(
            serde_json::to_value(&error).unwrap(),
            serde_json::json!({"code": "task", "details": {"message": message}}),
        );
    }
}
