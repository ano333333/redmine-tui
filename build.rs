//! `datas/`を走査して、Webデモへ埋め込むfixtureの一覧を生成する。

use std::{env, fmt::Write, fs, path::Path};

const NUMBERED_DIRS: [&str; 3] = ["issues", "journals", "attachments"];

fn main() {
    let datas = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("datas");
    // include_str!は既存ファイルの変更しか追跡しないため、ファイルの追加・削除でも再生成されるよう
    // `datas/`全体を監視する。
    // demo moduleは`cfg(test)`でもcompileされ、build scriptからはそれを判別できないため、
    // web-demo featureの有無にかかわらず生成する。
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", datas.display());

    let mut arms = String::new();
    let mut code = String::new();
    for name in yaml_names(&datas) {
        push_arm(&mut arms, &datas, &name);
    }
    for dir in NUMBERED_DIRS {
        let mut ids: Vec<u32> = yaml_names(&datas.join(dir))
            .into_iter()
            .map(|name| {
                name.strip_suffix(".yml")
                    .and_then(|stem| stem.parse::<u32>().ok())
                    .filter(|id| name == format!("{id}.yml"))
                    .unwrap_or_else(|| panic!("expected numbered yaml file: datas/{dir}/{name}"))
            })
            .collect();
        ids.sort_unstable();
        for id in &ids {
            push_arm(&mut arms, &datas, &format!("{dir}/{id}.yml"));
        }
        writeln!(
            code,
            "const {}_IDS: &[u32] = &{ids:?};",
            dir.trim_end_matches('s').to_uppercase()
        )
        .unwrap();
    }
    writeln!(
        code,
        "fn embedded_fixture(path: &str) -> Option<&'static str> {{\n    Some(match path {{\n{arms}        _ => return None,\n    }})\n}}"
    )
    .unwrap();

    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("demo_fixtures.rs");
    fs::write(out, code).unwrap();
}

fn yaml_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap_or_else(|err| panic!("{}: {err}", dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "yml"))
        .map(|path| path.file_name().unwrap().to_str().unwrap().to_owned())
        .collect();
    names.sort_unstable();
    names
}

fn push_arm(arms: &mut String, datas: &Path, relative: &str) {
    let absolute = datas.join(relative);
    let absolute = absolute.to_str().unwrap();
    writeln!(arms, "        {relative:?} => include_str!({absolute:?}),").unwrap();
}
