use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::router::Router;

impl<S: Send + 'static> Router<S> {
    pub fn typescript(&self) -> String {
        let mut out = String::new();
        for decl in self.types.decls() {
            writeln!(out, "export {decl}").unwrap();
        }
        out.push_str("\nexport type Methods = {\n");
        for (name, method) in &self.methods {
            writeln!(
                out,
                "  \"{name}\": {{ args: {}, out: {} }};",
                method.args, method.out
            )
            .unwrap();
        }
        out.push_str("};\n");
        out.push_str("\nexport type BytesMethods = {\n");
        for (name, method) in &self.bytes {
            writeln!(
                out,
                "  \"{name}\": {{ body: Blob | ArrayBuffer, headers: {}, out: {} }};",
                headers(&method.headers),
                method.out
            )
            .unwrap();
        }
        out.push_str("};\n");
        write_map(&mut out, "Slices", &self.slices);
        write_map(&mut out, "Families", &self.families);
        write_map(&mut out, "Events", &self.events);
        out
    }

    pub fn write_typescript(&self, dir: &Path) -> io::Result<PathBuf> {
        fs::create_dir_all(dir)?;
        let path = dir.join("rpc.ts");
        fs::write(&path, self.typescript())?;
        Ok(path)
    }
}

fn headers(names: &[String]) -> String {
    if names.is_empty() {
        return "Record<string, never>".to_owned();
    }
    let fields: Vec<String> = names
        .iter()
        .map(|name| format!("\"{name}\": string"))
        .collect();
    format!("{{ {} }}", fields.join(", "))
}

fn write_map<'a>(
    out: &mut String,
    name: &str,
    map: impl IntoIterator<Item = (&'a String, &'a String)>,
) {
    writeln!(out, "\nexport type {name} = {{").unwrap();
    for (key, ty) in map {
        writeln!(out, "  \"{key}\": {ty};").unwrap();
    }
    out.push_str("};\n");
}
