use run_report::{run_id, RunMeta, RunWriter, StepInput, StepResult};

const GOLDEN: &str = r#"{
  "id": "fixed-2026-12-23",
  "git_sha": "abc1234",
  "binary": "pa-merida",
  "date": "2026-12-23",
  "host": "box",
  "env": "headless",
  "steps": [
    {
      "name": "Type hello",
      "keys": "h e l l o",
      "expected": "composer shows hello",
      "result": "pass",
      "screenshot": "01-type-hello.png",
      "a11y": "01-type-hello.a11y.json",
      "note": ""
    },
    {
      "name": "No pixels",
      "keys": "",
      "expected": "",
      "result": "unverified",
      "screenshot": null,
      "a11y": null,
      "note": "tree only"
    }
  ]
}
"#;

#[test]
fn run_json_matches_golden_and_is_live_after_each_step() {
    let base = std::env::temp_dir().join(format!("run-report-golden-{}", std::process::id()));
    let meta = RunMeta {
        git_sha: "abc1234".into(),
        binary: "pa-merida".into(),
        date: "2026-12-23".into(),
        host: "box".into(),
        env: "headless".into(),
    };
    let mut writer = RunWriter::with_id(&base, "fixed-2026-12-23".into(), meta).unwrap();
    let json_path = writer.dir().join("run.json");

    let empty: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&json_path).unwrap()).unwrap();
    assert_eq!(empty["steps"].as_array().unwrap().len(), 0);

    writer
        .step(StepInput {
            name: "Type hello",
            keys: "h e l l o",
            expected: "composer shows hello",
            result: Some(StepResult::Pass),
            png: Some(b"png"),
            a11y_json: Some("{}"),
            note: "",
        })
        .unwrap();
    let after_one: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&json_path).unwrap()).unwrap();
    assert_eq!(after_one["steps"].as_array().unwrap().len(), 1);

    writer
        .step(StepInput { name: "No pixels", note: "tree only", ..Default::default() })
        .unwrap();
    assert_eq!(std::fs::read_to_string(&json_path).unwrap(), GOLDEN);
    assert_eq!(std::fs::read(writer.dir().join("01-type-hello.png")).unwrap(), b"png");
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn run_id_is_four_home_row_letters_and_the_date() {
    let id = run_id("seed", "2026-12-23");
    assert_eq!(id, run_id("seed", "2026-12-23"));
    let (code, date) = id.split_once('-').unwrap();
    assert_eq!(date, "2026-12-23");
    assert_eq!(code.len(), 4);
    assert!(code.chars().all(|c| "asdfjkl".contains(c)));
}
