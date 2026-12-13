//! One release number: the workspace's. The iPhone app and the schema `$id`s carry the same one.

use crate::{read_json, root};

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[test]
fn the_app_ships_the_workspace_release() {
    let project = std::fs::read_to_string(root().unwrap().join("apps/ios/project.yml")).unwrap();
    let line = project.lines().find_map(|l| l.trim().strip_prefix("MARKETING_VERSION: ")).unwrap();
    assert_eq!(line.trim_matches('"'), VERSION);
}

#[test]
fn schema_ids_name_the_release() {
    for entry in std::fs::read_dir(root().unwrap().join("schema/v1")).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        if name.ends_with(".schema.json") {
            let want = format!("https://raw.githubusercontent.com/byobot/byobot/v{VERSION}/schema/v1/{name}");
            assert_eq!(read_json(&format!("schema/v1/{name}")).unwrap()["$id"], want.as_str());
        }
    }
}
