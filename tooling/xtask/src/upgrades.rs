use std::path::Path;

use crate::util::{Result, output, root};

const LISTS: [&str; 2] = ["store/migrations.rs", "gamedb/schema.rs"];

fn steps(source: &str) -> Result<Vec<String>> {
    let file = syn::parse_file(source).map_err(|cause| cause.to_string())?;
    let list = file
        .items
        .into_iter()
        .find_map(|item| match item {
            syn::Item::Const(item) if item.ident == "MIGRATIONS" => Some(*item.expr),
            _ => None,
        })
        .ok_or("there is no MIGRATIONS list")?;
    let syn::Expr::Reference(list) = list else {
        return Err("MIGRATIONS is not a list".into());
    };
    let syn::Expr::Array(list) = *list.expr else {
        return Err("MIGRATIONS is not a list".into());
    };
    list.elems
        .into_iter()
        .map(|step| match step {
            syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(sql),
                ..
            }) => Ok(sql.value().replace('\r', "")),
            _ => Err("a step of MIGRATIONS is not its SQL".to_string()),
        })
        .collect()
}

fn kept(released: &[String], now: &[String], release: &str) -> Result {
    match (0..released.len()).find(|index| released.get(*index) != now.get(*index)) {
        None => Ok(()),
        Some(index) => Err(format!(
            "migration {index} is not the one {release} shipped, so its players' databases would \
             not open: put the shipped step back there and move the new one to the end"
        )),
    }
}

pub fn verify(release: &str) -> Result {
    let shipped = output("git", &["ls-tree", "-r", "--name-only", release])?;
    let current = output("git", &["ls-files"])?;
    for list in LISTS {
        let find = |files: &str| {
            files
                .lines()
                .find(|file| Path::new(file).ends_with(Path::new("src").join(list)))
                .map(str::to_string)
        };
        let then =
            find(&shipped).ok_or_else(|| format!("{release} has no {list} to compare with"))?;
        let now = find(&current).ok_or_else(|| format!("{list} is gone, but {release} has it"))?;
        let then = output("git", &["show", &format!("{release}:{then}")])?;
        let source = std::fs::read_to_string(root().join(&now)).map_err(|e| e.to_string())?;
        kept(&steps(&then)?, &steps(&source)?, release)
            .map_err(|cause| format!("{now}: {cause}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(steps: &[&str]) -> String {
        format!(
            "pub(crate) const MIGRATIONS: &[&str] = &[{}];",
            steps.join(", ")
        )
    }

    #[test]
    fn a_step_put_before_a_shipped_one_is_refused() {
        let shipped = steps(&list(&["r#\"A\"#", "\"B\""])).unwrap();
        assert_eq!(shipped, ["A", "B"]);
        let check = |now: &[&str]| kept(&shipped, &steps(&list(now)).unwrap(), "v1");
        assert!(check(&["\"A\"", "\"B\"", "\"C\""]).is_ok());
        assert!(
            check(&["\"A\"", "\"C\"", "\"B\""])
                .unwrap_err()
                .contains("migration 1")
        );
        assert!(check(&["\"A\""]).is_err());
    }

    #[test]
    fn both_databases_upgrade_steps_are_read() {
        let files = output("git", &["ls-files"]).unwrap();
        for list in LISTS {
            let file = files
                .lines()
                .find(|file| Path::new(file).ends_with(Path::new("src").join(list)))
                .unwrap_or_else(|| panic!("no {list}"));
            let source = std::fs::read_to_string(root().join(file)).unwrap();
            assert!(!steps(&source).unwrap().is_empty(), "{file}");
        }
    }
}
