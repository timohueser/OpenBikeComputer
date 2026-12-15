//! Translate edits to a release into exact parts before any source discovery.
use std::collections::BTreeSet;
use std::path::Path;

use schemars::JsonSchema;
use serde::Serialize;

use super::holding::{Need, RegionSources};
use super::{publish_cli::FROM, update_cli::needed, Code, Error};
use crate::product::{Addition, Product};

struct Rules {
    included: Vec<&'static str>,
    additions: Vec<Addition>,
}

impl Rules {
    fn new(root: &Path, target: &str, products: &[&dyn Product]) -> Self {
        let included: Vec<_> = needed(root, target, products).flat_map(|p| p.required().iter().copied()).collect();
        let mut additions = Vec::new();
        for product in products {
            for part in product.required() {
                if !included.contains(part) {
                    additions.push(Addition::single(part));
                }
            }
            additions.extend(product.additions());
        }
        Self { included, additions }
    }

    fn edit(&self, current: &[String], add: &[String], remove: &[String]) -> Result<Vec<String>, Error> {
        let mut on: BTreeSet<_> = current.iter().cloned().collect();
        on.extend(self.included.iter().map(|p| p.to_string()));
        for (edits, enable) in [(add, true), (remove, false)] {
            for name in edits {
                if !enable && self.included.contains(&name.as_str()) {
                    return Err(Code::Usage
                        .error(format!("Every release of this target includes {name}. Drop --remove {name}.")));
                }
                let part = name.as_str();
                let members = match self.additions.iter().find(|a| a.name == name) {
                    Some(a) if !a.parts.is_empty() => a.parts,
                    _ if self.included.contains(&name.as_str())
                        || self.additions.iter().any(|a| a.members().any(|p| p == name)) =>
                    {
                        std::slice::from_ref(&part)
                    }
                    _ => return Err(Code::Usage.error(format!("Unknown release part `{name}`."))),
                };
                for member in members {
                    if enable {
                        on.insert(member.to_string());
                    } else {
                        on.remove(*member);
                    }
                }
            }
        }
        for choice in &self.additions {
            let Some((parent, reason)) = choice.requires else { continue };
            let required = self.additions.iter().find(|a| a.name == parent).expect("declared prerequisite");
            // An unrelated edit must preserve even a legacy partial selection.
            let unchanged = current.iter().any(|p| p == choice.name)
                && required.members().all(|p| on.contains(p) == current.iter().any(|old| old == p));
            if on.contains(choice.name) && !unchanged && !required.members().all(|p| on.contains(p)) {
                return Err(Code::Usage.error(reason));
            }
        }
        Ok(on.into_iter().collect())
    }
}

pub(super) fn resolve(
    root: &Path,
    target: &str,
    products: &[&dyn Product],
    current: &[String],
    add: &[String],
    remove: &[String],
) -> Result<Vec<String>, Error> {
    Rules::new(root, target, products).edit(current, add, remove)
}

fn selected(choice: &Addition, on: &[String]) -> Vec<String> {
    choice.members().filter(|part| on.iter().any(|p| p == part)).map(String::from).collect()
}

/// Collapse complete bundles and identify partial ones without changing the saved parts.
pub(super) fn contents(products: &[&dyn Product], on: &[String]) -> Vec<String> {
    let mut names = on.to_vec();
    for choice in products.iter().flat_map(|p| p.additions()).filter(|a| !a.parts.is_empty()) {
        let members = selected(choice, on);
        if !members.is_empty() {
            names.retain(|p| !members.contains(p));
            names.push(if members.len() == choice.parts.len() {
                choice.name.into()
            } else {
                format!("partial-{}", choice.name)
            });
        }
    }
    names
}

#[derive(Default, Serialize, JsonSchema)]
pub struct Choices {
    pub included: Vec<&'static str>,
    pub additions: Vec<Choice>,
    /// A preview can bake even while publication is blocked.
    pub preview: bool,
}

#[derive(Serialize, JsonSchema)]
pub struct Choice {
    pub name: &'static str,
    pub selected: Vec<String>,
    pub partial: bool,
    /// Why the operator cannot add or complete this choice here.
    pub add_blocked: Option<String>,
    pub remove_blocked: Option<String>,
    pub missing: Option<&'static str>,
}

pub(super) fn for_area(
    root: &Path,
    products: &[&dyn Product],
    current: &[String],
    (add, remove): (&[String], &[String]),
    area: &RegionSources,
) -> Result<Choices, Error> {
    let rules = Rules::new(root, FROM, products);
    let on = rules.edit(current, add, remove)?;
    let mut additions = Vec::new();
    for choice in &rules.additions {
        let name = choice.name;
        let selected = selected(choice, &on);
        let partial = !selected.is_empty() && selected.len() < choice.parts.len();
        let missing = choice.source.filter(|id| {
            !area
                .sources
                .iter()
                .any(|s| s.source == *id && s.for_region.need == Need::Held && s.for_region.version.is_some())
                || choice.model_prefix.is_some_and(|prefix| {
                    !area
                        .sources
                        .iter()
                        .any(|s| s.for_region.read_by.as_deref() == Some(id) && s.source.starts_with(prefix))
                })
        });
        let add_blocked = rules.edit(&on, &[name.into()], &[]).err().map(|e| e.message).or_else(|| {
            missing.map(|id| {
                let key =
                    area.sources.iter().find(|s| s.credential_missing && s.for_region.read_by.as_deref() == Some(id));
                match key {
                    Some(s) => format!("Preparing {id} needs the access key for {}.", s.source),
                    None => format!("No prepared {id} for this area."),
                }
            })
        });
        let remove_blocked = rules.edit(&on, &[], &[name.into()]).err().map(|e| e.message);
        additions.push(Choice { name, selected, partial, add_blocked, remove_blocked, missing });
    }
    let preview = products.iter().flat_map(|p| p.required()).any(|part| !on.iter().any(|p| p == part));
    Ok(Choices { included: rules.included, additions, preview })
}
