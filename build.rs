//! `src/`の`architecture!`宣言をguard-buildで検査し、`datas/`を走査してWebデモへ埋め込むfixtureの一覧を生成する。

use std::{env, fmt::Write, fs, path::Path};

const NUMBERED_DIRS: [&str; 3] = ["issues", "journals", "attachments"];

fn main() {
    import_guard_build::check_strict("src/main.rs");
    let datas = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("datas");
    // demo moduleは`cfg(test)`でもcompileされ、build scriptからはそれを判別できないため、
    // web-demo featureの有無にかかわらず生成する。
    println!("cargo:rerun-if-changed=build.rs");
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("demo_fixtures.rs");

    // include_str!は既存ファイルの変更しか追跡しないため、ファイルの追加・削除でも再生成されるよう
    // `datas/`全体を監視する。`datas/`がないと毎回再buildになるが、後から置いたときに空の一覧を残さない。
    println!("cargo:rerun-if-changed={}", datas.display());

    // native版はfixtureを使わないため、`datas/`を含まないソースツリーでもbuildできるようにする。
    if !datas.exists() && env::var_os("CARGO_FEATURE_WEB_DEMO").is_none() {
        fs::write(out, empty_catalog()).unwrap();
        return;
    }
    assert!(
        datas.is_dir(),
        "the web-demo feature embeds fixtures from {}, but the directory does not exist",
        datas.display()
    );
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

    fs::write(out, code).unwrap();
}

fn empty_catalog() -> String {
    let mut code = String::new();
    for dir in NUMBERED_DIRS {
        let name = dir.trim_end_matches('s').to_uppercase();
        writeln!(code, "const {name}_IDS: &[u32] = &[];").unwrap();
    }
    code.push_str("fn embedded_fixture(_path: &str) -> Option<&'static str> {\n    None\n}\n");
    code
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
