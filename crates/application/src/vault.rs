use crate::{App, AppError};

impl App {
    pub async fn vault_set(&self, key: &str, value: &str) -> Result<(), AppError> {
        if key.trim().is_empty() {
            return Err(AppError::InvalidInput("vault key must not be empty".into()));
        }
        self.vault.set(key, value).await?;
        Ok(())
    }

    pub async fn vault_get(&self, key: &str) -> Result<Option<String>, AppError> {
        Ok(self.vault.get(key).await?)
    }

    pub async fn vault_delete(&self, key: &str) -> Result<bool, AppError> {
        Ok(self.vault.delete(key).await?)
    }

    pub async fn vault_list(&self) -> Result<Vec<String>, AppError> {
        Ok(self.vault.list_keys().await?)
    }
}
