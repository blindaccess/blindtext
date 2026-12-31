//! Containers announced when entering and leaving them on the web.

use crate::Role;

/// Landmark types published by the `xml-roles` attribute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landmark {
    Banner,
    Complementary,
    ContentInfo,
    Main,
    Navigation,
    Region,
    Search,
    Generic,
}

impl Landmark {
    // Recognizes one token declared by the provider.
    fn from_token(token: &str) -> Option<Self> {
        match token {
            "banner" => Some(Self::Banner),
            "complementary" => Some(Self::Complementary),
            "contentinfo" => Some(Self::ContentInfo),
            "main" => Some(Self::Main),
            "navigation" => Some(Self::Navigation),
            "region" => Some(Self::Region),
            "search" => Some(Self::Search),
            _ => None,
        }
    }
}

/// Document region whose boundary changes the reading context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebContainer {
    List,
    Table,
    Quote,
    Form,
    Frame,
    Landmark(Landmark),
}

impl WebContainer {
    /// Tells whether only the web semantics of an object say if it is a container, and which one.
    #[must_use]
    pub const fn depends_on_attributes(role: Role) -> bool {
        matches!(role, Role::PointOfReference | Role::Section | Role::Panel)
    }

    /// Looks up a container from its accessible role and its web semantics.
    #[must_use]
    pub fn from_role(role: Role, xml_roles: Option<&str>) -> Option<Self> {
        Some(match role {
            Role::List | Role::ListOfDescriptions => Self::List,
            Role::Grid | Role::TableInTree => Self::Table,
            Role::Quote => Self::Quote,
            Role::InputForm => Self::Form,
            Role::DocumentWeb => Self::Frame,
            Role::PointOfReference | Role::Section | Role::Panel => {
                // the first role that is known is the one that counts, as in the browser
                let mut tokens = xml_roles.unwrap_or_default().split_ascii_whitespace();
                let first = tokens.find_map(|token| match token {
                    "form" => Some(Self::Form),
                    _ => Landmark::from_token(token).map(Self::Landmark),
                });
                let is_landmark = role == Role::PointOfReference;
                return first.or(is_landmark.then_some(Self::Landmark(Landmark::Generic)));
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // The first known role counts, a form among them, and a panel without one is no container.
    #[test]
    fn the_first_known_role_counts() {
        let of = |roles| WebContainer::from_role(Role::Panel, Some(roles));
        let navigation = Some(WebContainer::Landmark(Landmark::Navigation));
        assert_eq!(of("navigation form"), navigation);
        assert_eq!(of("form navigation"), Some(WebContainer::Form));
        assert_eq!(of("other navigation"), navigation);
        assert_eq!(of("other"), None);
        let generic = Some(WebContainer::Landmark(Landmark::Generic));
        assert_eq!(
            WebContainer::from_role(Role::PointOfReference, None),
            generic
        );
    }
}
