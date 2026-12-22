use uuid::Uuid;

pub type ConvId = Uuid;
pub type DeviceId = Uuid;
pub type ClientId = Uuid;
pub type UserId = String;
pub type Seq = i64;
pub type Millis = i64;

pub const STAR_CHAT_ID: ConvId = Uuid::from_u128(0x0000_0000_0000_7000_8000_7374_6172_6368);
pub const STAR_CHAT_TITLE: &str = "STAR Club";

pub const fn is_star_chat(id: ConvId) -> bool {
    id.as_u128() == STAR_CHAT_ID.as_u128()
}

#[cfg(test)]
mod tests {
    use super::{STAR_CHAT_ID, is_star_chat};
    use uuid::Uuid;

    #[test]
    fn star_chat_id_matches_canonical_uuid() {
        assert_eq!(
            STAR_CHAT_ID.to_string(),
            "00000000-0000-7000-8000-737461726368"
        );
        assert!(is_star_chat(STAR_CHAT_ID));
        assert!(!is_star_chat(Uuid::nil()));
    }
}
