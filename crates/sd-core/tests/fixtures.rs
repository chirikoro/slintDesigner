//! 検証用デザイン（poc/fixtures）がすべて読み込め、生成でき、保存形式として往復できることを確かめる。

use std::path::PathBuf;

fn fixtures() -> Vec<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../poc/fixtures");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "{} に検証用デザインがありません", dir.display());
    files
}

#[test]
fn all_fixtures_generate_slint() {
    for path in fixtures() {
        let doc = sd_core::from_json(&std::fs::read_to_string(&path).unwrap())
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let out = sd_core::to_slint(&doc, &sd_core::SlintOptions::default())
            .unwrap_or_else(|issues| panic!("{}: {issues:?}", path.display()));
        assert!(out.contains(&format!("export component {} inherits Rectangle", doc.name)));
        assert!(!out.contains("inherits Window"), "組み込み用のファイルに Window を含めない");
        for a in sd_core::api(&doc) {
            let decl = match a.kind {
                sd_core::ApiKind::Callback => format!("callback {}();", a.name),
                sd_core::ApiKind::In => format!("in property <{}> {}:", a.ty, a.name),
                sd_core::ApiKind::InOut => format!("in-out property <{}> {}:", a.ty, a.name),
            };
            assert!(out.contains(&decl), "{}: {decl} がありません", path.display());
            assert!(
                out.contains(&format!("root.{}", a.name)),
                "{}: {} がどこにもつながっていません",
                path.display(),
                a.name
            );
        }
    }
}

#[test]
fn all_fixtures_round_trip() {
    for path in fixtures() {
        let doc = sd_core::from_json(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let again = sd_core::from_json(&sd_core::to_json(&doc)).unwrap();
        assert_eq!(doc, again, "{} が保存形式として往復できません", path.display());
    }
}

#[test]
fn all_fixtures_reopen_from_exported_slint() {
    for path in fixtures() {
        let doc = sd_core::from_json(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let export = |doc: &sd_core::Document, prefix: &str| {
            let opts = sd_core::SlintOptions {
                asset_prefix: prefix.into(),
                embed_design: true,
                ..Default::default()
            };
            sd_core::to_slint(doc, &opts).unwrap_or_else(|issues| panic!("{}: {issues:?}", path.display()))
        };
        let out = export(&doc, "../");
        let back = sd_core::from_slint(&out).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(!back.edited, "{}: 手で直していないのに変更ありと判定された", path.display());
        // 開き直した文書（画像は .slint からの相対パス）を同じ場所へ書き出すと、まったく同じファイルになる
        assert_eq!(export(&back.doc, ""), out, "{} を開き直すと内容が変わります", path.display());
    }
}
