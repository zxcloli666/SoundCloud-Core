mod artist;
mod clean;
mod fold;
mod known;
mod links;
mod names;
mod split;
mod title;

pub use artist::{ArtistDisplay, artist_display};
pub use clean::{looks_like_role_tag, strip_noise_tags, strip_role_tags, strip_translit_parens};
pub use fold::fold_name;
pub use links::{
    ArtistLinkItem, ParticipantsBreakdown, album_target, artist_link_items, artist_target,
    participants,
};
pub use names::{co_primary_names, dedupe_by_fold, featured_names};
pub use split::{NamePart, TITLE_SEPARATORS, split_names, split_names_with_offsets};
pub use title::{TrackDisplay, display_title, track_display};

#[cfg(test)]
mod artist_tests;
#[cfg(test)]
mod fixture;
#[cfg(test)]
mod links_tests;
#[cfg(test)]
mod title_tests;
