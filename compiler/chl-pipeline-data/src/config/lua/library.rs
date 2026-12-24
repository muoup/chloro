use mlua::{Lua, Result, UserData, UserDataMethods, Value, Variadic};

use super::global;
use super::state::Shared;
use super::values::{fail, link_list, objects, patterns};
use crate::config::schema::LibraryConfig;

#[derive(Clone)]
struct LibraryHandle {
    state: Shared,
    package: usize,
}

pub(super) fn register(lua: &Lua, state: &Shared) -> Result<()> {
    global(lua, state, "library", |lua, state, ()| {
        let mut borrowed = state.borrow_mut();
        let package = borrowed.current;
        let draft = borrowed.package();
        if draft.library.is_some() {
            return Err(fail(lua, "library() is declared more than once"));
        }
        draft.library = Some(LibraryConfig::default());
        Ok(LibraryHandle { state: state.clone(), package })
    })
}

impl LibraryHandle {
    fn update(&self, lua: &Lua, change: impl FnOnce(&mut LibraryConfig)) -> Result<()> {
        let mut state = self.state.borrow_mut();
        if state.current != self.package {
            return Err(fail(lua, "a library belongs to another package and cannot be changed here"));
        }
        let library = state.packages[self.package]
            .library
            .as_mut()
            .expect("library handles exist once declared");
        change(library);
        Ok(())
    }
}

impl UserData for LibraryHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("match", |lua, this, values: Variadic<Value>| {
            let items = patterns(lua, values, "match pattern")?;
            this.update(lua, |library| library.matches.extend(items))?;
            Ok(this.clone())
        });
        methods.add_method("exclude", |lua, this, values: Variadic<Value>| {
            let items = patterns(lua, values, "exclude pattern")?;
            this.update(lua, |library| library.excludes.extend(items))?;
            Ok(this.clone())
        });
        methods.add_method("object", |lua, this, values: Variadic<Value>| {
            let directory = this.state.borrow().directory();
            let paths = objects(lua, &directory, values)?;
            this.update(lua, |library| library.objects.extend(paths))?;
            Ok(this.clone())
        });
        methods.add_method("link", |lua, this, values: Variadic<Value>| {
            let entries = link_list(lua, values)?;
            this.update(lua, |library| library.links.extend(entries))?;
            Ok(this.clone())
        });
    }
}
