use chl_pipeline::project::packages::{standalone, ProjectPackages};
use chl_pipeline_data::config::{load_project, CONFIG_FILE, DEBUG_PROFILE};
use chl_pipeline_data::package::{Package, PackageId, Packages};
use chl_pipeline_data::{CompilationUnit, CompilerBackend, CompilerConfig};
use std::path::{Path, PathBuf};

pub struct ProjectSettings {
    pub root: PathBuf,
    pub packages: Packages,
    pub compiler: CompilerConfig,
    fallback: PackageId,
}

impl ProjectSettings {
    pub fn new(root: &Path) -> Self {
        let (packages, fallback) = file_packages(root.to_path_buf());
        Self {
            root: root.to_path_buf(),
            compiler: CompilerConfig::new(CompilerBackend::Cranelift),
            packages,
            fallback,
        }
    }

    pub fn package(&self, file: &Path) -> &Package {
        self.packages.get(self.owner(file))
    }

    pub fn unit(&self, file: &Path) -> (Packages, CompilationUnit) {
        if let Some(unit) = self.packages.unit(self.owner(file), file) {
            return (self.packages.clone(), unit);
        }
        let directory = file.parent().unwrap_or(file).to_path_buf();
        let (packages, package) = file_packages(directory);
        let unit = packages
            .unit(package, file)
            .expect("a file lies under its own directory");
        (packages, unit)
    }

    fn owner(&self, file: &Path) -> PackageId {
        self.packages.owner(file).unwrap_or(self.fallback)
    }
}

pub fn find_project_root(file_path: &Path) -> PathBuf {
    let mut current = file_path.parent().unwrap_or(file_path);

    let mut search = current;
    loop {
        if search.join(CONFIG_FILE).is_file() {
            return search.to_path_buf();
        }
        match search.parent() {
            Some(parent) if parent != search => search = parent,
            _ => break,
        }
    }

    loop {
        if current.join(".internal").is_dir() || current.join(".git").is_dir() {
            return current.to_path_buf();
        }

        match current.parent() {
            Some(parent) if parent != current => current = parent,
            _ => {
                return file_path
                    .parent()
                    .unwrap_or_else(|| Path::new("/"))
                    .to_path_buf();
            }
        }
    }
}

pub fn load_project_settings(project_root: &Path) -> Result<ProjectSettings, String> {
    if !project_root.join(CONFIG_FILE).is_file() {
        return Ok(ProjectSettings::new(project_root));
    }

    let project = load_project(project_root, None).map_err(|error| error.message())?;
    let profile = project
        .profile(DEBUG_PROFILE)
        .expect("every project has the debug profile");
    let profile_directory = project_root.join(".internal").join(&profile.name);
    let packages = ProjectPackages::new(&project, &profile.settings, &profile_directory)
        .map_err(|error| error.message())?;
    let backend = profile.settings.backend.unwrap_or(CompilerBackend::Cranelift);
    Ok(ProjectSettings {
        root: project_root.to_path_buf(),
        compiler: profile.settings.compiler(backend),
        fallback: packages.id(0),
        packages: packages.packages,
    })
}

fn file_packages(directory: PathBuf) -> (Packages, PackageId) {
    standalone(directory.clone(), vec![], vec![], None).unwrap_or_else(|_| {
        let mut packages = Packages::default();
        let package = packages.push(Package::new(None, directory));
        (packages, package)
    })
}
