use crate::util::Result;
use serde_json::Value;

pub fn in_group(groups: &Value, group: &str) -> bool {
    groups["groups"]
        .as_array()
        .is_some_and(|groups| groups.iter().any(|g| g["name"].as_str() == Some(group)))
}

pub fn run(args: &[String]) -> Result {
    let [groups, group] = args else {
        return Err(
            "testflight-has needs the file of `asc builds groups list` and the group's name."
                .into(),
        );
    };
    let text = std::fs::read_to_string(groups).map_err(|cause| format!("{groups}: {cause}"))?;
    let answer: Value =
        serde_json::from_str(&text).map_err(|cause| format!("{groups}: {cause}"))?;
    if in_group(&answer, group) {
        println!("{group}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn groups(names: &[&str]) -> Value {
        let groups: Vec<Value> = names
            .iter()
            .map(|name| json!({"id": "1", "name": name, "type": "external", "membership": "explicit"}))
            .collect();
        json!({"buildId": "b", "complete": true, "groupCount": groups.len(), "groups": groups})
    }

    #[test]
    fn a_build_already_in_the_public_beta_is_not_sent_again() {
        assert!(in_group(&groups(&["Public Beta"]), "Public Beta"));
    }

    #[test]
    fn a_build_in_no_group_or_another_goes_to_the_public_beta() {
        assert!(!in_group(&groups(&[]), "Public Beta"));
        assert!(!in_group(&groups(&["Internal"]), "Public Beta"));
    }
}
