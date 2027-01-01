//! What tells profiles apart. A name is only a label, so the identifier decides what belongs to a profile.
pub(super) type Id = [u8; 16];

/// The one way in which an identifier is written.
pub(super) fn spell(id: Id) -> String {
    format!("{:032x}", u128::from_be_bytes(id))
}

/// Zero is refused, because an engine can take it for "no profile".
pub(super) fn identifier(text: &str) -> Option<Id> {
    let id = u128::from_str_radix(text, 16).ok().filter(|id| *id != 0)?.to_be_bytes();
    (spell(id) == text).then_some(id)
}
