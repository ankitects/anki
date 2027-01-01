// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

use std::collections::HashSet;

use unicase::UniCase;

use super::join_tags;
use super::split_tags;
use crate::prelude::*;

pub(crate) struct TagMatcher {
    prefixes: Vec<String>,
    new_tags: HashSet<String>,
}

/// Helper to match any of the provided space-separated tags in a space-
/// separated list of tags, and replace the prefix.
///
/// Tags are compared with the same Unicode case folding as the tag registry
/// and tag tree, so every stored spelling of a tag participates in the
/// operation.
///
/// Tracks seen tags during replacement, so the tag list can be updated as well.
impl TagMatcher {
    pub fn new(space_separated_tags: &str) -> Result<Self> {
        let prefixes = split_tags(space_separated_tags)
            .map(ToString::to_string)
            .collect();

        Ok(Self {
            prefixes,
            new_tags: HashSet::new(),
        })
    }

    pub fn is_match(&self, space_separated_tags: &str) -> bool {
        split_tags(space_separated_tags).any(|tag| self.match_prefix(tag).is_some())
    }

    pub fn replace(&mut self, space_separated_tags: &str, replacement: &str) -> String {
        let tags: Vec<_> = split_tags(space_separated_tags)
            .map(|tag| {
                if let Some(prefix) = self.match_prefix(tag) {
                    let out = format!("{replacement}{}", &tag[prefix.len()..]);
                    if !self.new_tags.contains(&out) {
                        self.new_tags.insert(out.clone());
                    }
                    out
                } else {
                    tag.to_string()
                }
            })
            .collect();

        join_tags(tags.as_slice())
    }

    /// The `replacement` function should return the text to use as a
    /// replacement.
    pub fn replace_with_fn<F>(&mut self, space_separated_tags: &str, replacer: F) -> String
    where
        F: Fn(&str) -> String,
    {
        let tags: Vec<_> = split_tags(space_separated_tags)
            .map(|tag| {
                if let Some(prefix) = self.match_prefix(tag) {
                    let replacement = replacer(prefix);
                    let out = format!("{replacement}{}", &tag[prefix.len()..]);
                    if !self.new_tags.contains(&out) {
                        self.new_tags.insert(out.clone());
                    }
                    out
                } else {
                    tag.to_string()
                }
            })
            .collect();

        join_tags(tags.as_slice())
    }

    /// Remove any matching tags. Does not update seen_tags.
    pub fn remove(&mut self, space_separated_tags: &str) -> String {
        let tags: Vec<_> = split_tags(space_separated_tags)
            .filter(|&tag| self.match_prefix(tag).is_none())
            .map(ToString::to_string)
            .collect();

        join_tags(tags.as_slice())
    }

    /// Returns all replaced values that were used, so they can be registered
    /// into the tag list.
    pub fn into_new_tags(self) -> HashSet<String> {
        self.new_tags
    }

    /// Return the prefix of `tag` that matches one of the configured tags,
    /// comparing `::`-separated components with Unicode case folding.
    fn match_prefix<'a>(&self, tag: &'a str) -> Option<&'a str> {
        let tag_components: Vec<_> = tag.split("::").collect();
        for prefix in &self.prefixes {
            let prefix_components: Vec<_> = prefix.split("::").collect();
            if prefix_components.len() > tag_components.len() {
                continue;
            }
            let components_match = prefix_components
                .iter()
                .zip(tag_components.iter())
                .all(|(prefix_component, tag_component)| {
                    UniCase::new(*prefix_component) == UniCase::new(*tag_component)
                });
            if components_match {
                let prefix_len = tag_components[..prefix_components.len()]
                    .iter()
                    .map(|component| component.len())
                    .sum::<usize>()
                    + 2 * (prefix_components.len() - 1);
                return Some(&tag[..prefix_len]);
            }
        }
        None
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn matching() -> Result<()> {
        let re = TagMatcher::new("one two")?;
        assert!(!re.is_match(" foo "));
        assert!(re.is_match(" foo one "));
        assert!(re.is_match(" two foo "));

        let mut re = TagMatcher::new("foo")?;
        assert!(re.is_match("foo"));
        assert!(re.is_match(" foo "));
        assert!(re.is_match(" bar foo baz "));
        assert!(re.is_match(" bar FOO baz "));
        assert!(!re.is_match(" bar foof baz "));
        assert!(!re.is_match(" barfoo "));

        let mut as_xxx = |text| re.replace(text, "xxx");

        assert_eq!(&as_xxx(" baz FOO "), " baz xxx ");
        assert_eq!(&as_xxx(" x foo::bar x "), " x xxx::bar x ");
        assert_eq!(
            &as_xxx(" x foo::bar bar::foo x "),
            " x xxx::bar bar::foo x "
        );
        assert_eq!(
            &as_xxx(" x foo::bar foo::bar::baz x "),
            " x xxx::bar xxx::bar::baz x "
        );

        Ok(())
    }

    #[test]
    fn matches_unicode_case_folded_tags() -> Result<()> {
        let mut matcher = TagMatcher::new("Straße")?;
        assert!(matcher.is_match("Straße"));
        assert!(matcher.is_match("STRASSE::child"));
        assert!(matcher.is_match("straße::child"));
        assert!(!matcher.is_match("STRASSEother"));

        assert_eq!(
            matcher.replace(" Straße::a STRASSE::b other ", "target"),
            " target::a target::b other "
        );
        assert_eq!(
            matcher.into_new_tags(),
            HashSet::from(["target::a".to_string(), "target::b".to_string()])
        );

        Ok(())
    }

    #[test]
    fn does_not_conflate_distinct_unicode_tags() -> Result<()> {
        // U+A7C0 and U+A7C1 are distinct in the tag registry's Unicode tables.
        let matcher = TagMatcher::new("Ꟑ")?;
        assert!(matcher.is_match("Ꟑ"));
        assert!(!matcher.is_match("ꟁ"));

        Ok(())
    }
}
