use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SerializedError {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing_runtimes: Option<Vec<String>>,
}

#[derive(Debug, Error)]
pub enum AppError {
    #[error("{0}")]
    Io(#[from] std::io::Error),

    #[error("数据库错误: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("JSON 解析或序列化错误: {0}")]
    Json(#[from] serde_json::Error),

    #[error("网络请求错误: {0}")]
    Http(#[from] reqwest::Error),

    #[error("ZIP 压缩包错误: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("未找到资源: {0}")]
    NotFound(String),

    #[error("参数或格式无效: {0}")]
    InvalidInput(String),

    #[error("安全校验失败: {0}")]
    SecurityViolation(String),

    #[error("缺少必要外部工具: {0}")]
    MissingExternalTool(String),

    #[error("{0}")]
    PasswordRequired(String),

    #[error("{message}")]
    Detailed { message: String, details: String },

    #[error("{message}")]
    MissingRuntimes {
        message: String,
        missing: Vec<String>,
    },

    #[error("校验和验证失败: {0}")]
    ChecksumMismatch(String),

    #[error("操作冲突: {0}")]
    Conflict(String),

    #[error("{0}")]
    Other(String),
}

impl AppError {
    pub fn code(&self) -> &'static str {
        match self {
            AppError::Io(_) => "io_error",
            AppError::Database(_) => "db_error",
            AppError::Json(_) => "json_error",
            AppError::Http(_) => "http_error",
            AppError::Zip(_) => "zip_error",
            AppError::NotFound(_) => "not_found",
            AppError::InvalidInput(_) => "invalid_input",
            AppError::SecurityViolation(_) => "security_violation",
            AppError::MissingExternalTool(_) => "missing_external_tool",
            AppError::PasswordRequired(_) => "password_required",
            AppError::Detailed { .. } => "detailed_error",
            AppError::MissingRuntimes { .. } => "missing_runtimes",
            AppError::ChecksumMismatch(_) => "checksum_mismatch",
            AppError::Conflict(_) => "conflict",
            AppError::Other(_) => "other",
        }
    }

    pub fn to_serialized(&self) -> SerializedError {
        let missing_runtimes = match self {
            AppError::MissingRuntimes { missing, .. } => Some(missing.clone()),
            _ => None,
        };
        let details = match self {
            AppError::Detailed { details, .. } => Some(details.clone()),
            _ => None,
        };
        SerializedError {
            code: self.code().to_string(),
            message: self.to_string(),
            details,
            missing_runtimes,
        }
    }
}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.to_serialized().serialize(serializer)
    }
}

pub type AppResult<T> = Result<T, AppError>;
