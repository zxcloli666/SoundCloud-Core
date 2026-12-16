mod core;
mod entities;
mod insights;
mod social;
mod sonic;

pub use core::{
    RecapActKind, RecapArchetype, RecapData, RecapHighlight, RecapLyricLine, RecapPrevYear,
    RecapState, RecapStatus, RecapTotals, RecapTrackRef, RecapWindowStatus,
};
pub use entities::{RecapArtist, RecapBadge, RecapCalendarDay, RecapEra, RecapRhythm, RecapTrack};
pub use insights::{
    RecapBingeDay, RecapCountryBucket, RecapDatedTrack, RecapDayNightContrast, RecapDecadeBucket,
    RecapDesktopCrown, RecapDropTrap, RecapGeography, RecapInsights, RecapLanguageBucket,
    RecapLoveAtFirstPlay, RecapMarathon, RecapMilestoneTrack, RecapRareGem, RecapRecordDay,
    RecapRepeatStreak, RecapSecretObsession, RecapSkipReflex, RecapStreak, RecapTimeMachine,
    RecapUnderground, RecapUntouchableTrack,
};
pub use social::{
    RecapLoadArgs, RecapQuiz, RecapQuizArtistOption, RecapQuizTrackOption, RecapSoundTwin,
    RecapTwinVisibilityArgs, RecapTwinVisibilityResponse,
};
pub use sonic::{
    RecapGalaxyPoint, RecapSonicAxis, RecapSonicCluster, RecapSonicDna, RecapSonicOpposites,
    RecapSonicPivot,
};

pub(super) fn default_true() -> bool {
    true
}
