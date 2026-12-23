use std::{collections::BTreeMap, env, fs, path::PathBuf};

// Discover language packs at build time. Sorted, embedded tables keep
// localization independent of the working directory and the package layout.
fn catalogs() {
    println!("cargo:rerun-if-changed=locales");
    let mut packs = BTreeMap::new();
    for entry in fs::read_dir("locales").unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        let code = path.file_stem().unwrap().to_str().unwrap().to_owned();
        let mut strings: BTreeMap<String, String> =
            serde_json::from_slice(&fs::read(&path).unwrap())
                .unwrap_or_else(|e| panic!("{code}: {e}"));
        let name = strings.remove("_name").expect("missing language name");
        assert!(
            !name.trim().is_empty()
                && strings
                    .values()
                    .all(|s| !s.trim().is_empty() && !s.contains('\0')),
            "invalid string in {code}"
        );
        packs.insert(code, (name, strings));
    }
    let reference = &packs["en"].1;
    let mut out = String::from("static CATALOGS: &[Catalog]=&[\n");
    for (code, (name, strings)) in &packs {
        for (key, value) in reference {
            let other = strings
                .get(key)
                .unwrap_or_else(|| panic!("missing {code}/{key}"));
            for param in ["{n}", "{name}"] {
                assert_eq!(
                    value.matches(param).count(),
                    other.matches(param).count(),
                    "{code}/{key}"
                );
            }
        }
        assert_eq!(reference.len(), strings.len(), "unexpected keys in {code}");
        out.push_str(&format!(
            "Catalog{{code:{code:?},name:{name:?},strings:&{:?}}},\n",
            strings.iter().collect::<Vec<_>>()
        ));
    }
    out.push_str("];");
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("catalogs.rs"),
        out,
    )
    .unwrap();
}
fn main() {
    catalogs();
    println!("cargo:rerun-if-changed=whicc.rc");
    println!("cargo:rerun-if-changed=whicc.manifest");
    println!("cargo:rerun-if-changed=whicc.ico");
    embed_resource::compile("whicc.rc", embed_resource::NONE)
        .manifest_required()
        .unwrap();
}
