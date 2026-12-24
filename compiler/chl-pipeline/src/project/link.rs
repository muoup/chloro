use std::path::PathBuf;

use chl_pipeline_data::config::{LinkEntry, ProjectConfig};

pub struct LinkInputs {
    pub own_objects: Vec<PathBuf>,
    pub dependency_objects: Vec<PathBuf>,
    pub dependencies: Vec<usize>,
    pub ffi_libs: Vec<usize>,
    pub links: Vec<LinkEntry>,
}

pub fn link_inputs(project: &ProjectConfig, target: usize) -> LinkInputs {
    let target_config = &project.targets[target];
    let package = target_config.package;
    let dependencies = project
        .dep_closure(package)
        .into_iter()
        .filter(|other| *other != package)
        .collect::<Vec<_>>();
    let ffi_libs = target_config
        .ffi_includes
        .iter()
        .map(|include| include.target)
        .collect::<Vec<_>>();

    let mut own_objects = Vec::new();
    extend_unique(&mut own_objects, &target_config.objects);
    if let Some(library) = &project.packages[package].library {
        extend_unique(&mut own_objects, &library.objects);
    }

    let mut dependency_objects = Vec::new();
    for &dependency in &dependencies {
        if let Some(library) = &project.packages[dependency].library {
            extend_unique(&mut dependency_objects, &library.objects);
        }
    }

    let mut links = Vec::new();
    extend_unique(&mut links, &target_config.links);
    for index in std::iter::once(package).chain(dependencies.iter().copied()) {
        if let Some(library) = &project.packages[index].library {
            extend_unique(&mut links, &library.links);
        }
    }
    for &ffi_lib in &ffi_libs {
        extend_unique(&mut links, &link_inputs(project, ffi_lib).links);
    }
    LinkInputs {
        own_objects,
        dependency_objects,
        dependencies,
        ffi_libs,
        links,
    }
}

fn extend_unique<T: Clone + PartialEq>(into: &mut Vec<T>, items: &[T]) {
    for item in items {
        if !into.contains(item) {
            into.push(item.clone());
        }
    }
}
