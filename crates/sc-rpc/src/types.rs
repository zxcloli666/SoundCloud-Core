use std::collections::BTreeMap;

use ts_rs::{Config, TS, TypeVisitor};

#[derive(Default)]
pub struct Types {
    decls: BTreeMap<String, String>,
}

impl Types {
    pub fn add<T: TS + 'static + ?Sized>(&mut self) -> String {
        let config = config();
        Collect {
            config: &config,
            decls: &mut self.decls,
        }
        .visit::<T>();
        T::name(&config)
    }

    pub fn decls(&self) -> impl Iterator<Item = &String> {
        self.decls.values()
    }
}

fn config() -> Config {
    Config::new().with_large_int("number")
}

struct Collect<'a> {
    config: &'a Config,
    decls: &'a mut BTreeMap<String, String>,
}

impl TypeVisitor for Collect<'_> {
    fn visit<T: TS + 'static + ?Sized>(&mut self) {
        T::visit_generics(self);
        if T::output_path().is_none() {
            return;
        }
        let ident = T::ident(self.config);
        let decl = T::decl(self.config);
        if let Some(known) = self.decls.get(&ident) {
            assert!(*known == decl, "two different types export as {ident}");
            return;
        }
        self.decls.insert(ident, decl);
        T::visit_dependencies(self);
    }
}
