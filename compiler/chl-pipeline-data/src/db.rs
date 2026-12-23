use crate::CompilationUnit;
use crate::hmir::HMIRUnitRegistry;
use chl_namespace::module::NamespacePath;
use chl_preparse_data::PreparseContents;
use chl_preparse_data::registry::GlobalPreparseRegistry;
use chl_tokens::token::Token;
use rustc_hash::FxHashMap;
use std::sync::{Arc, RwLock, RwLockReadGuard};

#[derive(Debug)]
pub struct ModuleData {
    module_units: RwLock<FxHashMap<NamespacePath, CompilationUnit>>,

    pub preparse_registry: GlobalPreparseRegistry,
    pub lex_tokens: ModuleMap<Box<[Token]>>,
    pub preparse_base: ModuleMap<PreparseContents>,
    pub hmir: HMIRUnitRegistry,
}

impl Default for ModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData {
    pub fn new() -> Self {
        ModuleData {
            module_units: RwLock::new(FxHashMap::default()),

            preparse_registry: GlobalPreparseRegistry::default(),
            lex_tokens: ModuleMap::new(".chl-tokens"),
            preparse_base: ModuleMap::new(".chl-preparse"),
            hmir: HMIRUnitRegistry::new(),
        }
    }

    pub fn register_unit(&self, unit: &CompilationUnit) {
        self.module_units
            .write()
            .expect("register_unit: Deadlock detected")
            .insert(unit.namespace().clone(), unit.clone());
    }

    pub fn unit_for_namespace(&self, namespace: &NamespacePath) -> Option<CompilationUnit> {
        self.module_units
            .read()
            .expect("unit_for_module: Deadlock detected")
            .get(namespace)
            .cloned()
    }
}

#[derive(Debug)]
pub struct ModuleMap<Data> {
    pub storage_extension: String,
    loaded_data: RwLock<FxHashMap<NamespacePath, Arc<Data>>>,
}

impl<Data> ModuleMap<Data> {
    pub fn new(data_suffix: &str) -> Self {
        ModuleMap {
            storage_extension: data_suffix.to_string(),
            loaded_data: RwLock::new(FxHashMap::default()),
        }
    }

    pub fn get(&self, key: &NamespacePath) -> Arc<Data> {
        let lock = self
            .loaded_data
            .read()
            .expect("Failed to acquire read lock on loaded data");

        lock.get(key)
            .unwrap_or_else(|| {
                println!(
                    "Data with suffix {} does not contain information for unit: {}",
                    self.storage_extension, key
                );
                println!("Keys: {:?}", lock.keys().collect::<Vec<_>>());
                panic!("Data not found in the module map")
            })
            .clone()
    }

    pub fn insert(&self, key: impl Into<NamespacePath>, data: Data) {
        let mut lock = self
            .loaded_data
            .write()
            .expect("Failed to acquire write lock on loaded data");

        lock.insert(key.into(), Arc::from(data));
    }

    pub fn lock(&self) -> RwLockReadGuard<'_, FxHashMap<NamespacePath, Arc<Data>>> {
        self.loaded_data
            .read()
            .expect("Failed to acquire read lock on loaded data")
    }
}
