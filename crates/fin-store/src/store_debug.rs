//! `Debug` for [`Store`]: the project and where it lives, not its state.

use crate::Store;

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store")
            .field("project_id", &self.project_id)
            .field("db_path", &self.db_path)
            .field("project_dir", &self.project_dir)
            .finish()
    }
}
