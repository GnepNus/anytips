use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("保险库尚未初始化")]
    NotInitialized,
    #[error("保险库已经初始化")]
    AlreadyInitialized,
    #[error("保险库已锁定")]
    Locked,
    #[error("主密码至少需要 10 个字符")]
    WeakPassword,
    #[error("主密码不正确")]
    InvalidPassword,
    #[error("找不到该记录")]
    ItemNotFound,
    #[error("输入无效：{0}")]
    InvalidInput(String),
    #[error("保险库代际或标识不匹配")]
    VaultMismatch,
    #[error("数据已损坏或无法解密")]
    InvalidData,
    #[error("加密错误：{0}")]
    Crypto(String),
    #[error("存储错误：{0}")]
    Storage(String),
    #[error("同步数据错误：{0}")]
    Sync(String),
    #[error("IO 错误：{0}")]
    Io(#[from] std::io::Error),
    #[error("SQLite 错误：{0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("Automerge 错误：{0}")]
    Automerge(String),
    #[error("序列化错误：{0}")]
    Serialization(#[from] serde_json::Error),
}

pub type CoreResult<T> = Result<T, CoreError>;

impl From<automerge::AutomergeError> for CoreError {
    fn from(value: automerge::AutomergeError) -> Self {
        Self::Automerge(value.to_string())
    }
}
