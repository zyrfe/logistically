//! Names for the country's settlements, made of the same parts as those of the towns the
//! simulation lays out.
use crate::map::{NAME_ENDS, NAME_STARTS};
use logistically_core::Rng;

/// What goes before a name once every plain one has been given.
const BEFORE: &[&str] = &["New", "Upper", "Lower", "Great", "Little", "Old", "North", "South", "East", "West"];

/// So many names, no two alike and none beginning with one of those taken: always the same
/// for a seed. The first given, to the largest places, are the plain ones.
pub(super) fn names(seed: u64, count: usize, taken: &[&str]) -> Vec<String> {
    let mut rng = Rng::new(seed ^ 0x706C_6163_6573);
    let plain: Vec<String> = NAME_STARTS
        .iter()
        .flat_map(|start| NAME_ENDS.iter().map(move |end| format!("{start}{end}")))
        .filter(|name| !taken.iter().any(|t| t.starts_with(name.as_str())))
        .collect();
    let mut names = plain.clone();
    shuffle(&mut names, &mut rng);
    if count > names.len() {
        let mut more: Vec<String> =
            BEFORE.iter().flat_map(|before| plain.iter().map(move |name| format!("{before} {name}"))).collect();
        shuffle(&mut more, &mut rng);
        names.extend(more);
    }
    // Several thousand are enough for any map; past them the names are numbered.
    let made = names.len();
    names.extend((made..count).map(|n| format!("Settlement {}", n + 1)));
    names.truncate(count);
    names
}

fn shuffle(names: &mut [String], rng: &mut Rng) {
    for i in (1..names.len()).rev() {
        names.swap(i, rng.below(i + 1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn names_are_stable_and_never_given_twice() {
        let taken = ["Ashford", "Kesmoor"];
        let some = names(1870, 6_000, &taken);
        assert_eq!(some, names(1870, 6_000, &taken));
        assert_ne!(some[..20], names(7, 6_000, &taken)[..20]);
        assert_eq!(some.iter().collect::<BTreeSet<_>>().len(), 6_000);
        assert!(!some.iter().any(|n| n == "Ashford" || n == "Kesmoor"));
        // A longer list begins like a shorter one, so a name does not hang on the count.
        assert_eq!(names(1870, 300, &taken)[..], some[..300]);
    }
}
