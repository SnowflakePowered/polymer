use super::StorageService;
use polymer_deno::polymer::ConsoleStorage;

impl StorageService {
    pub fn client(&self) -> ConsoleStorage {
        ConsoleStorage::from_actor(&self.actor)
    }
}
